//! Рисование без окна: кадр рисуется в картинку в памяти видеокарты и читается обратно.
//! Нужно для автотестов и CI, где окна нет.

use ash::vk;

use crate::context::{Core, GpuContext, GpuOptions};
use crate::demo::{Demo, DemoScene, Msaa};
use crate::graph::{Access, ImageState, RenderGraph, TransientPool};
use crate::pipeline::color_range;
use crate::resources::GpuResources;
use crate::shaders::ShaderLibrary;
use crate::timing::{GpuFrameTimings, GpuTimer};
use crate::{AdapterInfo, GpuError, VkResultExt};

/// Картинка в sRGB, как окно: в файле и на экране цвета одинаковые.
const FORMAT: vk::Format = vk::Format::R8G8B8A8_SRGB;

/// Картинка кадра: пиксели RGBA по 8 бит в sRGB (как на экране), строка за строкой сверху вниз.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FrameImage {
    /// Ширина в пикселях.
    pub width: u32,
    /// Высота в пикселях.
    pub height: u32,
    /// Пиксели RGBA, `width * height * 4` байт.
    pub rgba: Vec<u8>,
}

impl FrameImage {
    /// Цвет пикселя `(x, y)`, отсчёт от левого верхнего угла.
    pub fn pixel(&self, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * self.width + x) * 4) as usize;
        [
            self.rgba[i],
            self.rgba[i + 1],
            self.rgba[i + 2],
            self.rgba[i + 3],
        ]
    }
}

/// Какой кадр песочницы нарисовать без окна.
#[derive(Clone, Debug, PartialEq)]
pub struct HeadlessScene {
    /// Размер картинки в пикселях.
    pub width: u32,
    pub height: u32,
    /// Момент времени сцены, секунды с запуска.
    pub time: f32,
    /// Нарисовать красную рамку ошибки шейдера.
    pub shader_error: bool,
    /// Какая сцена песочницы.
    pub scene: DemoScene,
    /// Сглаживание (если видеокарта не умеет столько, берётся ближайшее меньшее).
    pub msaa: Msaa,
    /// Края при MSAA «как в редакторах» (`true`) или физически точные.
    pub perceptual_edges: bool,
    /// Как рисовать залитые векторные фигуры.
    pub fill: crate::FillMode,
    /// Лупа векторной сцены (увеличение в 8 раз у края сердца).
    pub zoom: bool,
    /// Свои файлы для сцен «SVG» и «Motif»; без них там примеры.
    pub files: crate::UserFiles,
}

/// Сценарий игры для кадра без окна (проверка в движении, 6.4): где герой сцены «из
/// файла» встаёт в начале и что игрок нажимает. Мир шагает шагами логики (60 в секунду)
/// от нуля до момента кадра, как в окне, только без потока.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HeadlessPlay {
    /// Куда поставить героя в начале (середина его прямоугольника).
    pub start: Option<[f64; 2]>,
    /// Нажатия и отпускания по времени.
    pub inputs: Vec<PlayInput>,
    /// Фонтан частиц для замера (6.6) с начала сценария.
    pub fountain: bool,
    /// 2.5D-вид уровня (7.9) и как он рисуется; `None` — плоский вид.
    pub level: Option<crate::LevelRender>,
}

/// Нажатие или отпускание действия в момент `at`, секунды (живёт в мире игры, Д.3а).
pub use reyvec_frame::PlayInput;

/// Кадр, нарисованный без окна.
pub struct HeadlessImage {
    /// Сама картинка.
    pub image: FrameImage,
    /// На какой видеокарте нарисовано.
    pub adapter: AdapterInfo,
    /// Сколько видеокарта потратила на кадр (нет, если видеокарта не умеет замерять).
    pub gpu_timings: Option<GpuFrameTimings>,
    /// Камера кадра: середина и приближение.
    pub camera: ([f64; 2], f64),
    /// Герой сцены «из файла» в этом кадре.
    pub player: Option<reyvec_frame::PlayerView>,
    /// Частицы в этом кадре (6.6).
    pub particles: crate::ParticleStats,
    /// Запечённое поле расстояний сцены «3D» после кадра (7.10б), если оно считалось.
    pub field: Option<FieldSnapshot>,
    /// Счётчики сцены «3D» или 2.5D-вида этого кадра (7.18б): объекты и слова сцены,
    /// время процессора, пиксели края (прочитаны после кадра). `None` — кадр плоский.
    pub space_stats: Option<crate::SpaceStats>,
    /// Сколько фигур сцены «3D» нарисовано через поле слоя (опыт 7.18б).
    pub field_shapes: usize,
    /// Поле уровня 2.5D-вида (7.18в).
    pub level_field: crate::LevelFieldStatus,
}

/// Запечённое поле расстояний, прочитанное с видеокарты: где стоят слои и числа.
pub struct FieldSnapshot {
    pub window: reyvec_sdf::field3d::FieldWindow,
    /// Слои подряд, по `size³` half float.
    pub halves: Vec<u16>,
}

impl FieldSnapshot {
    /// Число в точке с мировым номером `w` слоя `level`.
    pub fn value(&self, level: usize, w: glam::IVec3) -> f32 {
        let size = self.window.size as usize;
        half_to_f32(self.halves[level * size * size * size + self.window.slot(w)])
    }
}

use reyvec_sdf::layer_field::half_to_f32;

impl HeadlessImage {
    /// Пиксель под точкой сцены `p` (с учётом камеры), если он в кадре.
    pub fn scene_pixel(&self, p: [f64; 2]) -> Option<[u8; 4]> {
        let (w, h) = (f64::from(self.image.width), f64::from(self.image.height));
        let aspect = w / h;
        let ([cx, cy], zoom) = self.camera;
        let sx = (p[0] - cx) * zoom;
        let sy = (p[1] - cy) * zoom;
        let x = ((sx / aspect + 1.0) * 0.5 * w).floor();
        let y = ((1.0 - sy) * 0.5 * h).floor();
        ((0.0..w).contains(&x) && (0.0..h).contains(&y))
            .then(|| self.image.pixel(x as u32, y as u32))
    }
}

impl HeadlessImage {
    /// Цвет пикселя `(x, y)`, отсчёт от левого верхнего угла.
    pub fn pixel(&self, x: u32, y: u32) -> [u8; 4] {
        self.image.pixel(x, y)
    }
}

/// Объекты, которые нужно убрать при любом исходе. Пустые дескрипторы убирать можно.
struct Resources<'a> {
    ctx: &'a GpuContext,
    image: vk::Image,
    image_memory: vk::DeviceMemory,
    view: vk::ImageView,
    buffer: vk::Buffer,
    buffer_memory: vk::DeviceMemory,
    pool: vk::CommandPool,
    fence: vk::Fence,
    gpu: Option<GpuResources>,
    demo: Option<Demo>,
    transients: TransientPool,
    timer: Option<GpuTimer>,
    /// Интерфейс игры поверх кадра (только в тестах, И.1).
    game_ui: Option<crate::game_ui::GameUiRenderer>,
}

impl Drop for Resources<'_> {
    fn drop(&mut self) {
        let d = &self.ctx.device;
        // SAFETY: ждём видеокарту, затем уничтожаем; null-дескрипторы допустимы.
        unsafe {
            let _ = d.device_wait_idle();
            if let Some(demo) = self.demo.take() {
                demo.destroy(self.ctx);
            }
            if let Some(ui) = self.game_ui.take() {
                ui.destroy(self.ctx);
            }
            self.transients.destroy(self.ctx);
            if let Some(mut timer) = self.timer.take() {
                timer.destroy(self.ctx);
            }
            if let Some(gpu) = self.gpu.take() {
                gpu.destroy(self.ctx);
            }
            d.destroy_fence(self.fence, None);
            d.destroy_command_pool(self.pool, None);
            d.destroy_buffer(self.buffer, None);
            d.free_memory(self.buffer_memory, None);
            d.destroy_image_view(self.view, None);
            d.destroy_image(self.image, None);
            d.free_memory(self.image_memory, None);
        }
    }
}

/// Рисует кадр песочницы без окна: тот же кадр, что в окне, только без панели счётчиков.
/// Игру даёт хозяин (`reyvec-app`): из неё берётся сцена «из файла» и сцена «3D».
pub fn render_headless(
    options: &GpuOptions,
    scene: &HeadlessScene,
    game: &mut dyn crate::GamePort,
) -> Result<HeadlessImage, GpuError> {
    render_headless_play(options, scene, None, game)
}

/// Как [`render_headless`], но сцена «из файла» играется по сценарию `play` до момента
/// кадра: так проверяется, как герой в движении выглядит со светом, тенями и уровнем.
pub fn render_headless_play(
    options: &GpuOptions,
    scene: &HeadlessScene,
    play: Option<&HeadlessPlay>,
    game: &mut dyn crate::GamePort,
) -> Result<HeadlessImage, GpuError> {
    let core = Core::new(options.validation, None)?;
    let ctx = GpuContext::new(core, options, None).map_err(|failed| failed.0)?;
    let frame = render(&ctx, scene, play, game)?;
    Ok(HeadlessImage {
        image: FrameImage {
            width: scene.width,
            height: scene.height,
            rgba: frame.rgba,
        },
        adapter: ctx.adapter.clone(),
        gpu_timings: frame.timings,
        camera: frame.camera,
        player: frame.player,
        particles: frame.particles,
        field: frame.field,
        space_stats: frame.space_stats,
        field_shapes: frame.field_shapes,
        level_field: frame.level_field,
    })
}

struct Rendered {
    rgba: Vec<u8>,
    timings: Option<GpuFrameTimings>,
    camera: ([f64; 2], f64),
    player: Option<reyvec_frame::PlayerView>,
    particles: crate::ParticleStats,
    field: Option<FieldSnapshot>,
    space_stats: Option<crate::SpaceStats>,
    field_shapes: usize,
    level_field: crate::LevelFieldStatus,
}

/// Читает буфер запечённого поля после законченного кадра.
fn read_field(
    ctx: &GpuContext,
    gpu: &mut GpuResources,
    demo: &Demo,
) -> Result<Option<FieldSnapshot>, GpuError> {
    let Some((id, window)) = demo.space_field_buffer() else {
        return Ok(None);
    };
    let size = window.size as u64;
    let bytes = size * size * size * reyvec_sdf::field3d::FIELD_LEVELS as u64 * 2;
    let read = gpu.create_buffer(
        ctx,
        bytes,
        vk::BufferUsageFlags::TRANSFER_DST,
        crate::BufferMemory::GpuToCpu,
        "чтение поля",
    )?;
    gpu.copy_buffer(ctx, id, read, bytes)?;
    let data = gpu.read_buffer(read, bytes as usize);
    gpu.destroy_buffer(read);
    Ok(data.map(|data| FieldSnapshot {
        window,
        halves: data
            .chunks_exact(2)
            .map(|c| u16::from_ne_bytes([c[0], c[1]]))
            .collect(),
    }))
}

/// Ответы замера фильтра (опыт Р4) после законченного кадра: обычные ядра, тензорные
/// ядра и размер картинки.
#[cfg(test)]
type BenchAnswers = (Vec<f32>, Option<Vec<f32>>, (u32, u32));

#[cfg(test)]
fn read_bench(
    ctx: &GpuContext,
    gpu: &mut GpuResources,
    demo: &Demo,
) -> Result<Option<BenchAnswers>, GpuError> {
    let Some((plain, tensor, (w, h))) = demo.tensor_bench_answers() else {
        return Ok(None);
    };
    let bytes = u64::from(w) * u64::from(h) * 4;
    let mut out = Vec::new();
    for id in [plain, tensor] {
        let read = gpu.create_buffer(
            ctx,
            bytes,
            vk::BufferUsageFlags::TRANSFER_DST,
            crate::BufferMemory::GpuToCpu,
            "чтение замера фильтра",
        )?;
        gpu.copy_buffer(ctx, id, read, bytes)?;
        let data = gpu.read_buffer(read, bytes as usize).unwrap_or_default();
        gpu.destroy_buffer(read);
        out.push(
            data.chunks_exact(4)
                .map(|c| f32::from_ne_bytes([c[0], c[1], c[2], c[3]]))
                .collect::<Vec<f32>>(),
        );
    }
    let tensor = out.pop().filter(|_| demo.tensor_bench().2);
    let plain = out.pop().unwrap_or_default();
    Ok(Some((plain, tensor, (w, h))))
}

/// Мир к кадру без окна: здесь хозяин — сама проверка, она и спрашивает игру (как
/// программа перед [`crate::WindowRenderer::render`]).
fn world_for(
    demo: &mut Demo,
    game: &mut dyn crate::GamePort,
    scene: DemoScene,
    time: f32,
) -> crate::WorldFeed {
    let ask = demo.world_ask(scene, time);
    game.world(&ask, demo.shapes_mut())
}

fn render(
    ctx: &GpuContext,
    scene: &HeadlessScene,
    play: Option<&HeadlessPlay>,
    game: &mut dyn crate::GamePort,
) -> Result<Rendered, GpuError> {
    let (width, height) = (scene.width, scene.height);
    let d = &ctx.device;
    let mut r = Resources {
        ctx,
        image: vk::Image::null(),
        image_memory: vk::DeviceMemory::null(),
        view: vk::ImageView::null(),
        buffer: vk::Buffer::null(),
        buffer_memory: vk::DeviceMemory::null(),
        pool: vk::CommandPool::null(),
        fence: vk::Fence::null(),
        gpu: None,
        demo: None,
        transients: TransientPool::new(),
        timer: None,
        game_ui: None,
    };
    let extent = vk::Extent2D { width, height };
    #[cfg(test)]
    let mut space_after: Option<reyvec_space::SpaceScene> = None;
    let size = u64::from(width) * u64::from(height) * 4;
    let no_memory = GpuError::Vulkan {
        what: "подходящий тип памяти",
        result: vk::Result::ERROR_OUT_OF_DEVICE_MEMORY,
    };

    // SAFETY: все объекты создаются на этом устройстве и убираются в Drop у Resources.
    unsafe {
        let image_info = vk::ImageCreateInfo::default()
            .image_type(vk::ImageType::TYPE_2D)
            .format(FORMAT)
            .extent(vk::Extent3D {
                width,
                height,
                depth: 1,
            })
            .mip_levels(1)
            .array_layers(1)
            .samples(vk::SampleCountFlags::TYPE_1)
            .tiling(vk::ImageTiling::OPTIMAL)
            .usage(vk::ImageUsageFlags::COLOR_ATTACHMENT | vk::ImageUsageFlags::TRANSFER_SRC)
            .initial_layout(vk::ImageLayout::UNDEFINED);
        r.image = d.create_image(&image_info, None).ctx("картинка")?;
        let req = d.get_image_memory_requirements(r.image);
        let mem_type = ctx
            .find_memory_type(req.memory_type_bits, vk::MemoryPropertyFlags::DEVICE_LOCAL)
            .or_else(|| {
                ctx.find_memory_type(req.memory_type_bits, vk::MemoryPropertyFlags::empty())
            })
            .ok_or(no_memory)?;
        r.image_memory = d
            .allocate_memory(
                &vk::MemoryAllocateInfo::default()
                    .allocation_size(req.size)
                    .memory_type_index(mem_type),
                None,
            )
            .ctx("память картинки")?;
        d.bind_image_memory(r.image, r.image_memory, 0)
            .ctx("привязка памяти картинки")?;
        r.view = d
            .create_image_view(
                &vk::ImageViewCreateInfo::default()
                    .image(r.image)
                    .view_type(vk::ImageViewType::TYPE_2D)
                    .format(FORMAT)
                    .subresource_range(color_range()),
                None,
            )
            .ctx("вид картинки")?;

        r.buffer = d
            .create_buffer(
                &vk::BufferCreateInfo::default()
                    .size(size)
                    .usage(vk::BufferUsageFlags::TRANSFER_DST)
                    .sharing_mode(vk::SharingMode::EXCLUSIVE),
                None,
            )
            .ctx("буфер чтения")?;
        let req = d.get_buffer_memory_requirements(r.buffer);
        let mem_type = ctx
            .find_memory_type(
                req.memory_type_bits,
                vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT,
            )
            .ok_or(GpuError::Vulkan {
                what: "память, видимая процессору",
                result: vk::Result::ERROR_OUT_OF_HOST_MEMORY,
            })?;
        r.buffer_memory = d
            .allocate_memory(
                &vk::MemoryAllocateInfo::default()
                    .allocation_size(req.size)
                    .memory_type_index(mem_type),
                None,
            )
            .ctx("память буфера")?;
        d.bind_buffer_memory(r.buffer, r.buffer_memory, 0)
            .ctx("привязка памяти буфера")?;

        r.gpu = Some(GpuResources::new(ctx)?);
        r.demo = Some(Demo::new(
            ctx,
            r.gpu.as_mut().expect("создано выше"),
            &ShaderLibrary::new(false),
            FORMAT,
            1,
            &scene.files,
        )?);
        // Шахматка меняет клетки со временем: загружаем ту, что нужна в момент scene.time.
        if let (Some(demo), Some(gpu)) = (r.demo.as_mut(), r.gpu.as_mut()) {
            // Первые файлы сцен: их читает игра, графика берёт готовое.
            let (text, dir) = scene.files.scene_text(game.example_file());
            let accepted = game.set_file(text, dir, demo.shapes_mut());
            demo.accept_world(accepted, None);
            let (text, dir) = scene.files.space_text();
            if let Some(space) = game.space_load(text, dir) {
                demo.set_space(space);
            }
            // Правка уровня в редакторе (перенос предмета): кадры до снимаемого рисуют
            // прежний файл, снимаемый — новый.
            #[cfg(test)]
            if let Some(before) = tests::SPACE_BEFORE.get() {
                space_after = Some(demo.space_scene().clone());
                demo.set_space(
                    reyvec_space::SpaceScene::parse_in(before, None).expect("прежний файл 3D"),
                );
            }
            // Мир с объёмом и листом (С.4): лист — в кадре объёма.
            demo.set_world_sheet(game.sheet());
            if let Some(play) = play {
                demo.set_fountain(play.fountain);
                game.set_play(reyvec_frame::PlayScript {
                    start: play.start,
                    inputs: play.inputs.clone(),
                });
            }
            demo.update(ctx, gpu, scene.time, scene.scene)?;
            demo.set_msaa(ctx, gpu, &ShaderLibrary::new(false), scene.msaa)?;
            demo.set_perceptual_edges(scene.perceptual_edges);
            demo.set_fill(scene.fill);
            demo.set_zoom(scene.zoom);
            // Шум против полос случайно сдвигает пиксели на ступень: эталоны сравниваются без
            // него.
            demo.set_dither(false);
            // Тесты поля сравнивают кадры с полем и без него и с «углами из поля» и без них.
            #[cfg(test)]
            demo.set_space_field(!tests::FIELD_OFF.get());
            #[cfg(test)]
            demo.set_space_ao_field(tests::AO_FROM_FIELD.get());
            // Опыт 7.18б: выдавленные фигуры через поле слоя.
            #[cfg(test)]
            demo.set_space_extrude_field(tests::EXTRUDE_FIELD.get());
            // Эталоны — в полном разрешении 3D на любой видеокарте; тесты 7.14 уменьшают.
            demo.set_space_scale(crate::SpaceScale::Full);
            #[cfg(test)]
            demo.set_space_scale(tests::SPACE_SCALE.get());
            #[cfg(test)]
            demo.set_space_fsr1(tests::SPACE_FSR1.get());
            #[cfg(test)]
            demo.set_space_rcas(tests::SPACE_RCAS.get());
            #[cfg(test)]
            demo.set_level_view(tests::LEVEL_VIEW.get());
            demo.set_level_render(crate::LevelRender::Sdf);
            #[cfg(test)]
            demo.set_level_render(tests::LEVEL_RENDER.get());
            if let Some(render) = play.and_then(|p| p.level) {
                demo.set_level_view(true);
                demo.set_level_render(render);
            }
            // Нормаль по всей сцене, как до 7.18д5 (для сравнения).
            #[cfg(test)]
            demo.set_full_normal(tests::FULL_NORMAL.get());
            // Без карт теней ламп (7.18е): где они затеняют.
            #[cfg(test)]
            demo.set_no_shadow_maps(tests::NO_SHADOW_MAPS.get());
            // Ближняя проба углов по формам и треугольниками (8.20г).
            #[cfg(test)]
            demo.set_exact_near_ao(tests::EXACT_NEAR_AO.get());
            // Полигоны без образцов MSAA (7.18е2): края призм как до него.
            #[cfg(test)]
            demo.set_no_mesh_msaa(tests::NO_MESH_MSAA.get());
            // Кадр «3D» через картинку сцены, как до 7.20а (для сравнения).
            #[cfg(test)]
            demo.set_no_direct(tests::NO_DIRECT.get());
            #[cfg(test)]
            tests::MESH_COUNTS.set(demo.mesh_counts());
            // Шаг в пустоте не длиннее клетки, как до 7.18д4 (для сравнения).
            #[cfg(test)]
            demo.set_space_free(!tests::FREE_OFF.get());
            // Сетка отсева по шарам, как до 8.8а (для сравнения).
            #[cfg(test)]
            demo.set_space_boxes(!tests::SPHERE_GRID.get());
            // Предметы только по шару, как до М.1в (для сравнения).
            #[cfg(test)]
            demo.set_space_object_boxes(!tests::SPHERES_ONLY.get());
            // Поле уровня в общем переборе, как до 7.18д3 (для сравнения).
            #[cfg(test)]
            demo.set_level_field_apart(!tests::LEVEL_FIELD_IN_LOOP.get());
            // Счётчики лучей (7.18д2).
            #[cfg(test)]
            demo.set_space_counters(
                ctx,
                gpu,
                &ShaderLibrary::new(false),
                tests::SPACE_COUNTERS.get(),
            )?;
            // По сценарию детали нужны там, где герой будет в момент кадра.
            let world = if scene.scene == DemoScene::File && game.playing() {
                let ask = crate::WorldAsk {
                    time: scene.time,
                    flat: true,
                    ..crate::WorldAsk::default()
                };
                game.world(&ask, demo.shapes_mut())
            } else {
                crate::WorldFeed::default()
            };
            demo.settle_details(ctx, gpu, extent, scene.time, scene.scene, world)?;
            // Перепекание поля на месте (7.18г): кадр до правки (поле печётся целиком),
            // потом правка снимка — и снимаемый кадр перепекает поле кусками.
            #[cfg(test)]
            {
                if tests::LEVEL_WARM.get() {
                    let world = world_for(demo, game, scene.scene, scene.time);
                    let _ = demo.prepare(
                        ctx,
                        gpu,
                        0,
                        extent,
                        scene.time,
                        scene.shader_error,
                        scene.scene,
                        world,
                    );
                }
                demo.set_level_edit(tests::LEVEL_EDIT.get());
            }
        }
        // Интерфейс игры из файла .rui поверх кадра (И.1).
        #[cfg(test)]
        if let Some(src) = tests::GAME_UI.get() {
            let gpu = r.gpu.as_mut().expect("ресурсы созданы выше");
            let mut ui = crate::game_ui::GameUiRenderer::new(
                ctx,
                gpu,
                &ShaderLibrary::new(false),
                FORMAT,
                1,
            )?;
            let mut screen = reyvec_ui::UiScreen::parse(src).expect("экран разбирается");
            // Живые фоны для проверок (И.6г): простой (слева красный, справа синий),
            // настоящий фон меню песочницы и сломанный.
            screen.set_effect(
                "test_fx.slang",
                "float4 effect(float2 uv, float2 size, float time) { return float4(1.0 - uv.x, 0.0, uv.x, 1.0); }",
            );
            screen.set_effect(
                "fx/sparks.slang",
                include_str!("../../../ui/fx/sparks.slang"),
            );
            screen.set_effect("bad.slang", "float4 effect(");
            // Картинка для проверок (И.6б): слева красная, справа синяя.
            screen.set_image(
                "test.png",
                reyvec_ui::image::UiImage::new(
                    4,
                    1,
                    [
                        [255, 0, 0, 255],
                        [255, 0, 0, 255],
                        [0, 0, 255, 255],
                        [0, 0, 255, 255],
                    ]
                    .concat(),
                ),
            );
            // Кадр ролика для проверок (Вд.2б): весь пурпурный, идёт потоком.
            screen.set_video_frame(
                "test.webm",
                reyvec_ui::image::UiImage::new(2, 2, [255, 0, 255, 255].repeat(4)),
            );
            // Второй слой поверх (И.4а): зелёный блок в правом верхнем углу.
            let mut top = reyvec_ui::UiScreen::parse(
                "screen Top { Rect().size(160, 120).background(#00FF00).anchor(top_right, margin: 40) }",
            )
            .expect("второй слой разбирается");
            let size = [width as f32, height as f32];
            let (draw, atlas) = screen.draw_with_atlas(size);
            let (top_draw, top_atlas) = top.draw_with_atlas(size);
            ui.set(ctx, gpu, &[(draw, atlas, 1), (top_draw, top_atlas, 2)])?;
            r.game_ui = Some(ui);
        }
        // Экран интерфейса в мире (И.7): рисуется в свою картинку, 3D кладёт её на экран.
        #[cfg(test)]
        if let Some((name, src, pixels)) = tests::WORLD_UI.get() {
            let gpu = r.gpu.as_mut().expect("ресурсы созданы выше");
            if r.game_ui.is_none() {
                r.game_ui = Some(crate::game_ui::GameUiRenderer::new(
                    ctx,
                    gpu,
                    &ShaderLibrary::new(false),
                    FORMAT,
                    1,
                )?);
            }
            let ui = r.game_ui.as_mut().expect("только что создан");
            let mut screen = reyvec_ui::UiScreen::parse(src).expect("экран в мире разбирается");
            let (draw, atlas) = screen.draw_with_atlas([pixels[0] as f32, pixels[1] as f32]);
            ui.set_world(
                ctx,
                gpu,
                &[crate::WorldUi {
                    name,
                    draw,
                    atlas,
                    key: 1,
                    pixels,
                }],
            )?;
            if let Some(demo) = r.demo.as_mut() {
                demo.set_world_screens(ui.world_textures());
            }
        }
        // Проверка на чтение незаполненной памяти (8.0).
        #[cfg(test)]
        r.transients
            .set_poison(tests::POISON.get(), tests::POISON_ONLY.get());
        // Замер краёв по частям (8.1).
        #[cfg(test)]
        if let Some(demo) = r.demo.as_mut() {
            demo.set_edge_probe(tests::EDGE_PROBE.get());
            demo.set_edge_creases(tests::EDGE_CREASES.get());
            demo.set_edge_shadow_reuse(tests::EDGE_SHADOW_REUSE.get());
            demo.set_edge_far_meters(tests::EDGE_FAR.get());
            demo.set_post_aa(tests::POST_AA.get());
            demo.set_space_triangles(tests::TRIANGLES.get());
            if tests::TRIANGLES.get() {
                demo.wait_space_meshes();
            }
            demo.set_plane_shadows(tests::PLANE_SHADOWS.get());
            demo.set_model_shadow_maps(tests::MODEL_SHADOW_MAPS.get());
            demo.set_models_per_frame(tests::MODELS_PER_FRAME.get());
            demo.set_model_clusters(tests::MODEL_CLUSTERS.get());
            // Тестовые сцены маленькие: кусочки в них проверяются всегда, а не по порогу.
            demo.set_model_clusters_auto(false);
            demo.set_model_occlusion(tests::MODEL_OCCLUSION.get());
            demo.set_space_rt(tests::SPACE_RT.get());
            demo.set_sun_cache(tests::SUN_CACHE.get());
            demo.set_shadow_reuse(tests::SHADOW_REUSE.get());
            demo.set_tensor_bench(tests::TENSOR_BENCH.get(), 0);
            demo.set_reflections(tests::REFLECTIONS.get());
            // Тесты 3D сверяют кадры пиксель в пиксель, а ореол разносит любое отличие
            // по соседям: в 3D свечение включает только свой тест.
            if scene.scene == DemoScene::Space {
                demo.set_glow(tests::GLOW.get());
            }
            demo.set_glossy(tests::GLOSSY.get());
            demo.set_path_ref(tests::PATH_FRAMES.get() > 0);
            demo.set_path_live(tests::LIVE_FRAMES.get() > 0);
            demo.set_path_restir(tests::PATH_RESTIR.get());
            demo.set_path_denoise(tests::PATH_DENOISE.get());
            demo.set_path_gi(tests::PATH_GI.get());
            demo.set_path_cache(tests::PATH_CACHE.get());
            demo.set_path_gi_quarter(tests::PATH_GI_QUARTER.get());
            demo.set_path_bounces(tests::PATH_BOUNCES.get());
        }
        r.timer = GpuTimer::new(ctx, 1)?;
        r.pool = d
            .create_command_pool(
                &vk::CommandPoolCreateInfo::default().queue_family_index(ctx.queue_family),
                None,
            )
            .ctx("командный пул")?;
        let cmd = d
            .allocate_command_buffers(
                &vk::CommandBufferAllocateInfo::default()
                    .command_pool(r.pool)
                    .level(vk::CommandBufferLevel::PRIMARY)
                    .command_buffer_count(1),
            )
            .ctx("командный буфер")?[0];
        r.fence = d
            .create_fence(&vk::FenceCreateInfo::default(), None)
            .ctx("забор")?;

        // Тени из прошлого кадра (опыт Р3): сначала кадр на 1/20 секунды раньше с той же
        // камерой, снимается второй. Эталон 3D: снимается последний из PATH_FRAMES кадров.
        #[cfg(test)]
        let pre_frames = if tests::SPACE_BEFORE.get().is_some() {
            2
        } else if tests::SHADOW_REUSE.get() || tests::WARM_SCENE.get().is_some() {
            1
        } else {
            tests::PATH_FRAMES
                .get()
                .max(tests::LIVE_FRAMES.get())
                .max(tests::FRAMES.get())
                .saturating_sub(1)
        };
        #[cfg(test)]
        for _ in 0..pre_frames {
            d.begin_command_buffer(
                cmd,
                &vk::CommandBufferBeginInfo::default()
                    .flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT),
            )
            .ctx("запись команд")?;
            let gpu = r.gpu.as_mut().expect("ресурсы созданы выше");
            let demo = r.demo.as_mut().expect("сцена создана выше");
            let (time, warm) = (
                scene.time - if tests::SHADOW_REUSE.get() { 0.05 } else { 0.0 },
                tests::WARM_SCENE.get().unwrap_or(scene.scene),
            );
            let world = world_for(demo, game, warm, time);
            let data = demo.prepare(ctx, gpu, 0, extent, time, scene.shader_error, warm, world);
            if data.has_solid() {
                demo.ensure_solid_shade(ctx, gpu, &ShaderLibrary::new(false), &data);
            }
            let mut graph = RenderGraph::new();
            let target = graph.import(
                "картинка теста",
                r.image,
                r.view,
                extent,
                FORMAT,
                ImageState::UNDEFINED,
                Some(Access::TransferSrc),
            );
            demo.add_passes(&mut graph, &gpu.bindless, data, target);
            graph.execute(ctx, cmd, &mut r.transients, &gpu.bindless, 0, None)?;
            d.end_command_buffer(cmd).ctx("конец записи команд")?;
            let cmds = [vk::CommandBufferSubmitInfo::default().command_buffer(cmd)];
            let submit = vk::SubmitInfo2::default().command_buffer_infos(&cmds);
            d.queue_submit2(ctx.queue, &[submit], r.fence)
                .ctx("отправка команд")?;
            d.wait_for_fences(&[r.fence], true, u64::MAX)
                .ctx("ожидание видеокарты")?;
            d.reset_fences(&[r.fence]).ctx("забор")?;
            d.reset_command_pool(r.pool, vk::CommandPoolResetFlags::empty())
                .ctx("командный пул")?;
        }
        #[cfg(test)]
        if let (Some(space), Some(demo)) = (space_after.take(), r.demo.as_mut()) {
            demo.set_space(space);
        }
        d.begin_command_buffer(
            cmd,
            &vk::CommandBufferBeginInfo::default()
                .flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT),
        )
        .ctx("запись команд")?;
        let gpu = r.gpu.as_mut().expect("ресурсы созданы выше");
        let demo = r.demo.as_mut().expect("сцена создана выше");
        let world = world_for(demo, game, scene.scene, scene.time);
        let data = demo.prepare(
            ctx,
            gpu,
            0,
            extent,
            scene.time,
            scene.shader_error,
            scene.scene,
            world,
        );
        if data.has_solid() {
            demo.ensure_solid_shade(ctx, gpu, &ShaderLibrary::new(false), &data);
        }
        let demo = &*demo;
        #[cfg(test)]
        tests::UPLOADS.set(demo.has_uploads());
        let camera = demo.camera_view();
        let player = demo.file_player();
        // Сломанный или оборванный скрипт сцены меняет кадр (монетки замирают): тест
        // должен упасть с понятной причиной, а не с разницей точек.
        #[cfg(test)]
        if let Some(info) = demo.script_info() {
            assert!(
                info.errors.is_empty(),
                "ошибки скриптов сцены: {:?}",
                info.errors
            );
        }
        let particles = demo.particle_stats();
        let mut game_ui_data = match r.game_ui.as_mut() {
            Some(ui) => ui.prepare(ctx, gpu, 0, extent, scene.time)?,
            None => None,
        };
        let gpu = &*gpu;
        let mut graph = RenderGraph::new();
        let target = graph.import(
            "картинка теста",
            r.image,
            r.view,
            extent,
            FORMAT,
            ImageState::UNDEFINED,
            None,
        );
        if let (Some(d), Some(ui)) = (game_ui_data.as_mut(), r.game_ui.as_ref()) {
            ui.add_world_passes(&mut graph, &gpu.bindless, d);
        }
        demo.add_passes(&mut graph, &gpu.bindless, data, target);
        if let (Some(d), Some(ui)) = (game_ui_data, r.game_ui.as_ref()) {
            ui.add_pass(&mut graph, &gpu.bindless, d, target);
        }
        let buffer = r.buffer;
        // Последний проход копирует готовую картинку в буфер, который читает процессор.
        graph.add_pass("чтение", &[(target, Access::TransferSrc)], move |p| {
            let region = vk::BufferImageCopy::default()
                .image_subresource(
                    vk::ImageSubresourceLayers::default()
                        .aspect_mask(vk::ImageAspectFlags::COLOR)
                        .layer_count(1),
                )
                .image_extent(vk::Extent3D {
                    width,
                    height,
                    depth: 1,
                });
            let to_host = [vk::BufferMemoryBarrier2::default()
                .buffer(buffer)
                .size(vk::WHOLE_SIZE)
                .src_stage_mask(vk::PipelineStageFlags2::COPY)
                .src_access_mask(vk::AccessFlags2::TRANSFER_WRITE)
                .dst_stage_mask(vk::PipelineStageFlags2::HOST)
                .dst_access_mask(vk::AccessFlags2::HOST_READ)
                .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)];
            // Замыкание внутри общего unsafe-блока функции. Граф перевёл картинку в
            // раскладку копирования, буфер жив до конца ожидания забора.
            p.device.cmd_copy_image_to_buffer(
                p.cmd,
                p.image(target),
                vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
                buffer,
                &[region],
            );
            p.device.cmd_pipeline_barrier2(
                p.cmd,
                &vk::DependencyInfo::default().buffer_memory_barriers(&to_host),
            );
        });
        if let Some(timer) = r.timer.as_mut() {
            timer.begin_frame(ctx, 0)?;
        }
        graph.execute(
            ctx,
            cmd,
            &mut r.transients,
            &gpu.bindless,
            0,
            r.timer.as_mut(),
        )?;
        d.end_command_buffer(cmd).ctx("конец записи команд")?;

        let cmds = [vk::CommandBufferSubmitInfo::default().command_buffer(cmd)];
        let submit = vk::SubmitInfo2::default().command_buffer_infos(&cmds);
        d.queue_submit2(ctx.queue, &[submit], r.fence)
            .ctx("отправка команд")?;
        d.wait_for_fences(&[r.fence], true, u64::MAX)
            .ctx("ожидание видеокарты")?;

        let ptr = d
            .map_memory(r.buffer_memory, 0, size, vk::MemoryMapFlags::empty())
            .ctx("чтение памяти")?;
        let pixels = std::slice::from_raw_parts(ptr.cast::<u8>(), size as usize).to_vec();
        d.unmap_memory(r.buffer_memory);
        // Кадр закончен: begin_frame той же ячейки читает его замеры.
        let timings = match r.timer.as_mut() {
            Some(timer) => {
                timer.begin_frame(ctx, 0)?;
                timer.last().cloned()
            }
            None => None,
        };
        let field = match (r.gpu.as_mut(), r.demo.as_ref()) {
            (Some(gpu), Some(demo)) if scene.scene == DemoScene::Space => {
                read_field(ctx, gpu, demo)?
            }
            _ => None,
        };
        // Ответы замера фильтра (опыт Р4).
        #[cfg(test)]
        if let (Some(gpu), Some(demo)) = (r.gpu.as_mut(), r.demo.as_ref())
            && let Some(answers) = read_bench(ctx, gpu, demo)?
        {
            tests::BENCH_OUT.set(Some(answers));
        }
        // Счётчики кадра (7.18б): число краёв читается теперь, когда кадр закончен (в
        // окне его читает подготовка следующего кадра той же ячейки).
        let space_stats = match (r.gpu.as_ref(), r.demo.as_ref()) {
            (Some(gpu), Some(demo)) => demo.space_stats().map(|mut s| {
                s.edge_pixels = demo.edge_pixels(gpu, 0);
                s.edge_unreliable = demo.edge_unreliable(gpu, 0);
                s.edge_pairs = demo.edge_pairs(gpu, 0);
                s.model_clusters = demo.model_clusters_of(gpu, 0);
                if let Some((rays, edges)) = demo.ray_counts(gpu, 0) {
                    s.rays = Some(rays);
                    s.edge_kinds = s.edge_pixels.map(|_| edges);
                }
                s
            }),
            _ => None,
        };
        let field_shapes = r.demo.as_ref().map_or(0, Demo::field_shapes);
        let level_field = r
            .demo
            .as_ref()
            .map_or_else(Default::default, Demo::level_field_status);
        Ok(Rendered {
            rgba: pixels,
            timings,
            camera,
            player,
            particles,
            field,
            space_stats,
            field_shapes,
            level_field,
        })
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::validation_error_count;
    use reyvec_vector::SceneItem;

    /// Кадр без окна с игрой из `reyvec-scene` (как у хозяина).
    fn render_headless(
        options: &GpuOptions,
        scene: &HeadlessScene,
    ) -> Result<HeadlessImage, GpuError> {
        render_headless_play(options, scene, None)
    }

    fn render_headless_play(
        options: &GpuOptions,
        scene: &HeadlessScene,
        play: Option<&HeadlessPlay>,
    ) -> Result<HeadlessImage, GpuError> {
        let mut game = crate::test_game::TestGame::default();
        super::render_headless_play(options, scene, play, &mut game)
    }

    /// Рисует кадр сцены этапа 2 (треугольник и спрайты в момент `time = 0`) в картинку `width × height`.
    fn render_triangle_headless(
        options: &GpuOptions,
        width: u32,
        height: u32,
    ) -> Result<HeadlessImage, GpuError> {
        render_headless(
            options,
            &HeadlessScene {
                width,
                height,
                time: 0.0,
                shader_error: false,
                scene: DemoScene::Gpu,
                msaa: Msaa::Off,
                perceptual_edges: false,
                fill: crate::FillMode::PerShape,
                zoom: false,
                files: crate::UserFiles::default(),
            },
        )
    }

    /// Поле, посчитанное видеокартой (7.10б), совпадает с моделью на процессоре
    /// (`reyvec_sdf::field3d`) в случайных точках всех слоёв.
    #[test]
    #[ignore = "нужен драйвер Vulkan"]
    fn baked_field_matches_cpu_model() {
        use reyvec_sdf::field3d::{
            BRICK, FIELD_LEVELS, band, level_step, round_half, solid_distance,
        };
        let options = GpuOptions {
            validation: true,
            gpu: None,
        };
        let time = 2.0;
        let scene = HeadlessScene {
            width: 160,
            height: 90,
            time,
            shader_error: false,
            scene: DemoScene::Space,
            msaa: Msaa::Off,
            perceptual_edges: false,
            fill: crate::FillMode::default(),
            zoom: false,
            files: crate::UserFiles::default(),
        };
        let errors = validation_error_count();
        let img = render_headless(&options, &scene).expect("кадр без окна");
        assert_eq!(validation_error_count(), errors, "ошибки проверки Vulkan");
        let field = img.field.expect("поле считалось");
        let space = reyvec_space::SpaceScene::parse(reyvec_space::space_file::EXAMPLE).unwrap();
        let frame = space.frame(time);
        let programs = crate::space::field_programs(&frame, &space.materials);
        let size = field.window.size;
        let mut seed = 99u32;
        let mut rnd = |n: i32| {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            (seed % n as u32) as i32
        };
        let mut near_surface = 0;
        for _ in 0..40000 {
            let level = rnd(FIELD_LEVELS as i32) as usize;
            let w = field.window.corners[level] + glam::IVec3::new(rnd(size), rnd(size), rnd(size));
            let step = level_step(level);
            let b = band(level);
            let cpu = round_half(solid_distance(&programs, w.as_vec3() * step, b).clamp(-b, b));
            let gpu = field.value(level, w);
            assert!(
                (cpu - gpu).abs() <= 1e-3 + cpu.abs() / 1024.0,
                "слой {level}, точка {w}: процессор {cpu}, видеокарта {gpu}"
            );
            if cpu.abs() < b {
                near_surface += 1;
            }
        }
        assert!(near_surface > 200, "точек у поверхностей: {near_surface}");
        assert_eq!(size % BRICK, 0);
    }

    /// Пересчёт кубиков поля на видеокарте у модели IsoClay из сгустков (С.0г, деревце
    /// из 310 правок деталями) совпадает с процессором — тот же проход, которым замер
    /// стенда меряет «мкс на кубик».
    #[test]
    #[ignore = "нужен драйвер Vulkan"]
    fn baked_field_matches_cpu_on_bench_model() {
        use reyvec_sdf::field3d::{FIELD_LEVELS, band, level_step, round_half, solid_distance};
        let options = GpuOptions {
            validation: true,
            gpu: None,
        };
        let text = r#"(format: "reyvec-space", version: 1,
            camera: Some((eye: (1.6, 1.4, 1.8), look_at: (0.0, 1.0, 0.0))),
            materials: [(name: "м", color: (0.5, 0.5, 0.5))],
            objects: [(name: "растение", material: "м", shape: Use(model: "bench/растение"))])"#;
        let dir = std::path::PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenes/3d"));
        let scene = HeadlessScene {
            width: 160,
            height: 90,
            time: 0.0,
            shader_error: false,
            scene: DemoScene::Space,
            msaa: Msaa::Off,
            perceptual_edges: false,
            fill: crate::FillMode::default(),
            zoom: false,
            files: crate::UserFiles {
                space: Some(text.into()),
                space_dir: Some(dir.clone()),
                ..Default::default()
            },
        };
        let errors = validation_error_count();
        let img = render_headless(&options, &scene).expect("кадр без окна");
        assert_eq!(validation_error_count(), errors, "ошибки проверки Vulkan");
        let field = img.field.expect("поле считалось");
        let space = reyvec_space::SpaceScene::parse_in(text, Some(&dir)).unwrap();
        let frame = space.frame(0.0);
        let programs = crate::space::field_programs(&frame, &space.materials);
        assert!(
            programs.len() > 8,
            "деревце делится на детали: {}",
            programs.len()
        );
        let size = field.window.size;
        let mut seed = 7u32;
        let mut rnd = |n: i32| {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            (seed % n as u32) as i32
        };
        let mut near_surface = 0;
        for _ in 0..40000 {
            let level = rnd(2) as usize % FIELD_LEVELS;
            let w = field.window.corners[level] + glam::IVec3::new(rnd(size), rnd(size), rnd(size));
            let step = level_step(level);
            let b = band(level);
            let cpu = round_half(solid_distance(&programs, w.as_vec3() * step, b).clamp(-b, b));
            let gpu = field.value(level, w);
            assert!(
                (cpu - gpu).abs() <= 1e-3 + cpu.abs() / 1024.0,
                "слой {level}, точка {w}: процессор {cpu}, видеокарта {gpu}"
            );
            if cpu.abs() < b {
                near_surface += 1;
            }
        }
        assert!(near_surface > 200, "точек у поверхности: {near_surface}");
    }

    thread_local! {
        /// Кадр без запечённого поля (для сравнения с кадром с полем).
        /// Экран интерфейса игры (.rui) поверх кадра (И.1).
        pub(super) static GAME_UI: std::cell::Cell<Option<&'static str>> =
            const { std::cell::Cell::new(None) };
        /// Экран интерфейса в мире (И.7): имя (`ui` у `Screen` сцены), текст .rui и размер
        /// картинки.
        pub(super) static WORLD_UI: std::cell::Cell<Option<(&'static str, &'static str, [u32; 2])>> =
            const { std::cell::Cell::new(None) };
        pub(super) static FIELD_OFF: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
        /// Кадр с «углами из поля» (7.10г).
        pub(super) static AO_FROM_FIELD: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
        /// Разрешение сцены «3D» (7.14).
        pub(super) static SPACE_SCALE: std::cell::Cell<crate::SpaceScale> =
            const { std::cell::Cell::new(crate::SpaceScale::Full) };
        /// 2.5D-вид уровня из файла (7.9).
        pub(super) static LEVEL_VIEW: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
        /// Полигоны без образцов MSAA (7.18е2).
        pub(super) static NO_MESH_MSAA: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
        /// Кадр «3D» через картинку сцены, как до 7.20а.
        pub(super) static NO_DIRECT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
        /// Образцы полигонов, которые умеет видеокарта прошлого кадра (7.18е2).
        pub(super) static MESH_COUNTS: std::cell::Cell<ash::vk::SampleCountFlags> =
            const { std::cell::Cell::new(ash::vk::SampleCountFlags::empty()) };
        /// Треугольники без карт теней ламп (7.18е).
        pub(super) static NO_SHADOW_MAPS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
        /// Треугольники с ближней пробой затенения в углах по формам (8.20г).
        pub(super) static EXACT_NEAR_AO: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
        /// Как рисуется 2.5D-вид (7.9б).
        pub(super) static LEVEL_RENDER: std::cell::Cell<crate::LevelRender> =
            const { std::cell::Cell::new(crate::LevelRender::Sdf) };
        /// Выдавленные фигуры сцены «3D» через поле слоя (опыт 7.18б).
        pub(super) static EXTRUDE_FIELD: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
        /// …и поле без прямоугольника фигуры, бесконечное, как у поля уровня 7.18в.
        pub(crate) static FIELD_NO_RECT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
        /// Правка снимка мира в 2.5D-виде (7.18г)…
        pub(super) static LEVEL_EDIT: std::cell::Cell<Option<fn(&mut reyvec_frame::Scene)>> =
            const { std::cell::Cell::new(None) };
        /// …и кадр до неё, чтобы поле испеклось без правки и перепеклось кусками.
        pub(super) static LEVEL_WARM: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
        /// Шаг в пустоте не длиннее клетки сетки, как до 7.18д4.
        pub(super) static FREE_OFF: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
        /// Сетка отсева по шарам-границам, как до 8.8а.
        pub(super) static SPHERE_GRID: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
        pub(super) static SPHERES_ONLY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
        /// Нормаль по всей сцене, как до 7.18д5.
        pub(super) static FULL_NORMAL: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
        /// Поле уровня в общем переборе объектов, как до 7.18д3.
        pub(super) static LEVEL_FIELD_IN_LOOP: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
        /// Кадр со счётчиками лучей (7.18д2).
        pub(super) static SPACE_COUNTERS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
        /// Замер краёв по частям (8.1).
        pub(super) static EDGE_PROBE: std::cell::Cell<crate::EdgeProbe> =
            const { std::cell::Cell::new(crate::EdgeProbe::Off) };
        /// Складки без доп. лучей (8.2); как в песочнице, по умолчанию включены.
        pub(super) static EDGE_CREASES: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
        /// Точные тени краёв только у границы тени (8.2б); по умолчанию включены.
        pub(super) static EDGE_SHADOW_REUSE: std::cell::Cell<bool> =
            const { std::cell::Cell::new(true) };
        /// Края: два луча вдали (8.11б), порог в метрах; как в песочнице, по умолчанию 0 —
        /// выключено.
        pub(super) static EDGE_FAR: std::cell::Cell<f32> = const { std::cell::Cell::new(0.0) };
        /// Сглаживание 3D по картинке вместо лучей краёв (8.12а); по умолчанию выключено.
        pub(super) static POST_AA: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
        /// Режим «треугольники» для 3D (8.20б).
        pub(super) static TRIANGLES: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
        /// Тени моделей от плоскостей граней, как до 8.15 (обычно — от кирпичей поля).
        pub(super) static PLANE_SHADOWS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
        pub(super) static MODEL_SHADOW_MAPS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
        pub(super) static MODELS_PER_FRAME: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
        /// Кусочки моделей (Кл.1); по умолчанию, как в песочнице, включены.
        pub(super) static MODEL_CLUSTERS: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
        /// Отсев закрытых кусочков моделей (Кл.2); по умолчанию, как в песочнице, включён.
        pub(super) static MODEL_OCCLUSION: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
        /// Растяжение FSR 1 уменьшенной «3D»; по умолчанию, как в песочнице, выключено.
        pub(super) static SPACE_FSR1: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
        /// Резкость RCAS при FSR 1; по умолчанию, как в песочнице, включена.
        pub(super) static SPACE_RCAS: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
        /// Тени через RT-ядра (опыт Р1); по умолчанию, как в песочнице, выключены.
        pub(super) static SPACE_RT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
        /// Кэш солнца (опыт Р2); по умолчанию выключен. В тестах карта меньше и печётся
        /// целиком в первом же кадре.
        pub(super) static SUN_CACHE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
        /// Тени из прошлого кадра (опыт Р3): снимаемому кадру предшествует кадр с той же
        /// камерой на 1/20 секунды раньше.
        pub(super) static SHADOW_REUSE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
        /// Свечение и переход к белому в сцене «3D» (8.16); в тестах по умолчанию выключено.
        pub(super) static GLOW: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
        /// Отражения у блестящих материалов (Л1).
        pub(super) static REFLECTIONS: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
        /// Эталон 3D: сколько кадров копить (снимается последний); 0 — эталон выключен.
        pub(super) static PATH_FRAMES: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
        /// Режим «качество»: сколько кадров снимать (снимается последний); 0 — выключен.
        pub(super) static LIVE_FRAMES: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
        /// Сколько кадров рисовать подряд и снять последний (0 и 1 — один; Кл.2: второму
        /// кадру есть пирамида глубины прошлого).
        pub(super) static FRAMES: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
        /// Отскоки путей эталона и режима «качество».
        pub(super) static PATH_BOUNCES: std::cell::Cell<u32> =
            const { std::cell::Cell::new(crate::path_ref::PATH_BOUNCES) };
        /// Шумодав режима «качество».
        pub(super) static PATH_DENOISE: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
        /// ReSTIR GI в режиме «качество».
        pub(super) static PATH_GI: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
        /// ReSTIR GI: новый отскок у одного пикселя из 4.
        pub(super) static PATH_GI_QUARTER: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
        /// Кэш света в режиме «качество».
        pub(super) static PATH_CACHE: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
        /// ReSTIR DI в режиме «качество».
        pub(super) static PATH_RESTIR: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
        /// Размытые отражения шероховатых материалов (Л2).
        pub(super) static GLOSSY: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
        /// Замер фильтра на тензорных ядрах (опыт Р4), картинка 1920×1088.
        pub(super) static TENSOR_BENCH: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
        /// Ответы замера фильтра последнего кадра.
        pub(super) static BENCH_OUT: std::cell::RefCell<Option<super::BenchAnswers>> =
            const { std::cell::RefCell::new(None) };
        /// Мусором залиты только картинки с этим именем (8.0).
        pub(super) static POISON_ONLY: std::cell::Cell<Option<&'static str>> =
            const { std::cell::Cell::new(None) };
        /// Файл сцены «3D» в кадрах перед снимаемым (редактор правит уровень между кадрами).
        pub(super) static SPACE_BEFORE: std::cell::Cell<Option<&'static str>> =
            const { std::cell::Cell::new(None) };
        /// Сцена кадра перед снимаемым (редактор переключил сцену между кадрами).
        pub(super) static WARM_SCENE: std::cell::Cell<Option<DemoScene>> =
            const { std::cell::Cell::new(None) };
        /// Были ли в снимаемом кадре копирования новых фигур.
        pub(super) static UPLOADS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
        /// Временные картинки залиты мусором (8.0).
        pub(super) static POISON: std::cell::Cell<Option<crate::graph::Poison>> =
            const { std::cell::Cell::new(None) };
    }

    /// Кадр «3D» сразу после кадра 2D с новыми фигурами (редактор: уровень 3D после сцены
    /// 2D и обратно) не повторяет загрузку фигур прошлого кадра: её временный буфер уже
    /// может быть удалён, и на RTX 5080 это роняло видеокарту (ERROR_DEVICE_LOST). Кадр
    /// 2D здесь — сцена «поток»: в ней новые фигуры появляются каждый кадр.
    #[test]
    #[ignore = "нужен драйвер Vulkan"]
    fn space_frame_after_2d_frame_does_not_repeat_uploads() {
        let options = GpuOptions {
            validation: true,
            gpu: None,
        };
        let scene = HeadlessScene {
            width: 160,
            height: 90,
            time: 1.0,
            shader_error: false,
            scene: DemoScene::Space,
            msaa: Msaa::Off,
            perceptual_edges: false,
            fill: crate::FillMode::default(),
            zoom: false,
            files: crate::UserFiles::default(),
        };
        let errors = validation_error_count();
        WARM_SCENE.set(Some(DemoScene::Stream));
        let img = render_headless(&options, &scene);
        WARM_SCENE.set(None);
        img.expect("кадр без окна");
        assert!(!UPLOADS.get(), "кадр «3D» повторил загрузку фигур кадра 2D");
        assert_eq!(validation_error_count(), errors, "ошибки проверки Vulkan");
    }

    /// Замер краёв по частям (8.1): каждый вариант рисуется без ошибок Vulkan и меняет
    /// только края — остальная картинка та же, что «как обычно».
    #[test]
    #[ignore = "нужен драйвер Vulkan"]
    fn edge_probes_change_only_edges() {
        let options = GpuOptions {
            validation: true,
            gpu: None,
        };
        let errors = validation_error_count();
        let base = render_headless(&options, &hollow_side()).expect("кадр");
        let edges = base
            .space_stats
            .as_ref()
            .and_then(|s| s.edge_pixels)
            .unwrap_or(0);
        assert!(edges > 0, "в кадре есть края");
        for probe in crate::EdgeProbe::ALL {
            EDGE_PROBE.set(probe);
            let frame = render_headless(&options, &hollow_side());
            EDGE_PROBE.set(crate::EdgeProbe::Off);
            let frame = frame.expect("кадр с замером краёв");
            let (changed, _, _) = image_diff(&base.image, &frame.image);
            eprintln!(
                "{}: отличаются {changed} пикселей, краёв {edges}",
                probe.title()
            );
            assert!(
                changed as u64 <= u64::from(edges),
                "{}: отличаются {changed} пикселей, а краёв только {edges}",
                probe.title()
            );
            if probe == crate::EdgeProbe::Off {
                assert_eq!(changed, 0, "«как обычно» не меняет кадр");
            }
        }
        assert_eq!(validation_error_count(), errors, "ошибки валидации");
    }

    /// Складки без доп. лучей (8.2) рисуют края почти так же, как доп. лучи с шагами по
    /// сцене: отличаются только пиксели краёв, и ненамного.
    #[test]
    #[ignore = "нужен драйвер Vulkan"]
    fn crease_edges_match_marched_edges() {
        let options = GpuOptions {
            validation: true,
            gpu: None,
        };
        let errors = validation_error_count();
        let room = HeadlessScene {
            width: 640,
            height: 360,
            time: 1.0,
            shader_error: false,
            scene: DemoScene::File,
            msaa: Msaa::X4,
            perceptual_edges: false,
            fill: crate::FillMode::Triangles,
            zoom: false,
            files: crate::UserFiles::default(),
        };
        let level = |render| HeadlessPlay {
            start: Some([-0.6, -0.5]),
            level: Some(render),
            ..Default::default()
        };
        let cases: Vec<(&str, HeadlessScene, Option<HeadlessPlay>)> = vec![
            ("3D", hollow_side(), None),
            (
                "2.5D, поле",
                room.clone(),
                Some(level(crate::LevelRender::Field)),
            ),
            (
                "2.5D, треугольники",
                room,
                Some(level(crate::LevelRender::Triangles)),
            ),
        ];
        for (name, scene, play) in &cases {
            EDGE_CREASES.set(false);
            let marched = render_headless_play(&options, scene, play.as_ref());
            EDGE_CREASES.set(true);
            let marched = marched.expect("кадр без складок");
            let creases = render_headless_play(&options, scene, play.as_ref()).expect("кадр");
            let edges = creases
                .space_stats
                .as_ref()
                .and_then(|s| s.edge_pixels)
                .unwrap_or(0);
            let (changed, worst, mean) = image_diff(&marched.image, &creases.image);
            eprintln!(
                "{name}: краёв {edges}, отличаются {changed} пикселей, \
                 наибольшая разница {worst}, средняя {mean:.4}"
            );
            assert!(edges > 0, "{name}: в кадре есть края");
            assert!(
                changed as u64 <= u64::from(edges),
                "{name}: отличаются {changed} пикселей, а краёв только {edges}"
            );
            assert!(mean < 0.5, "{name}: средняя разница {mean:.4}");
        }
        assert_eq!(validation_error_count(), errors, "ошибки валидации");
    }

    /// Точные тени краёв только у границы тени (8.2б): картинка почти та же, что с
    /// точными тенями у всех ненадёжных краёв (отличаются только пиксели краёв, и
    /// ненамного), а лучей тени краёв меньше.
    #[test]
    #[ignore = "нужен драйвер Vulkan"]
    fn edge_shadow_reuse_matches_exact_shadows() {
        use crate::counters::PASS_EDGE_SHADOWS;
        let options = GpuOptions {
            validation: true,
            gpu: None,
        };
        let errors = validation_error_count();
        let room = HeadlessScene {
            width: 640,
            height: 360,
            time: 1.0,
            shader_error: false,
            scene: DemoScene::File,
            msaa: Msaa::X4,
            perceptual_edges: false,
            fill: crate::FillMode::Triangles,
            zoom: false,
            files: crate::UserFiles::default(),
        };
        let level = |render| HeadlessPlay {
            start: Some([-0.6, -0.5]),
            level: Some(render),
            ..Default::default()
        };
        let cases: Vec<(&str, HeadlessScene, Option<HeadlessPlay>)> = vec![
            ("3D", hollow_side(), None),
            (
                "2.5D, поле",
                room.clone(),
                Some(level(crate::LevelRender::Field)),
            ),
            (
                "2.5D, треугольники",
                room,
                Some(level(crate::LevelRender::Triangles)),
            ),
        ];
        SPACE_COUNTERS.set(true);
        for (name, scene, play) in &cases {
            EDGE_SHADOW_REUSE.set(false);
            let exact = render_headless_play(&options, scene, play.as_ref());
            EDGE_SHADOW_REUSE.set(true);
            let exact = exact.expect("кадр с точными тенями");
            let reuse = render_headless_play(&options, scene, play.as_ref()).expect("кадр");
            let shadow_rays = |image: &HeadlessImage| {
                image
                    .space_stats
                    .as_ref()
                    .and_then(|s| s.rays)
                    .map(|r| r[PASS_EDGE_SHADOWS].rays)
                    .expect("лучи посчитаны")
            };
            let unreliable = reuse
                .space_stats
                .as_ref()
                .and_then(|s| s.edge_unreliable)
                .unwrap_or(0);
            let (before, after) = (shadow_rays(&exact), shadow_rays(&reuse));
            let (changed, worst, mean) = image_diff(&exact.image, &reuse.image);
            eprintln!(
                "{name}: ненадёжных краёв {unreliable}, лучей тени краёв {before} → {after}, \
                 отличаются {changed} пикселей, наибольшая разница {worst}, средняя {mean:.4}"
            );
            assert!(unreliable > 0, "{name}: в кадре есть ненадёжные края");
            assert!(after < before, "{name}: лучей тени краёв меньше");
            assert!(
                changed as u64 <= u64::from(unreliable),
                "{name}: отличаются {changed} пикселей, а ненадёжных краёв только {unreliable}"
            );
            assert!(mean < 0.5, "{name}: средняя разница {mean:.4}");
        }
        SPACE_COUNTERS.set(false);
        assert_eq!(validation_error_count(), errors, "ошибки валидации");
    }

    /// Текстура цвета модели (8.14б2): ящик `models/crate.glb` рисуется с картинкой досок
    /// — коричневый, с тёмной рамкой и светлыми досками, а не ровно-белый, как тот же ящик
    /// с белым материалом сцены. Так в обычном кадре (образцы MSAA, края), без образцов
    /// и при уменьшенном разрешении 3D (освещение своим проходом).
    #[test]
    #[ignore = "нужен драйвер Vulkan"]
    fn model_texture_colors_crate() {
        let options = GpuOptions {
            validation: true,
            gpu: None,
        };
        let errors = validation_error_count();
        let text = |material: &str| {
            format!(
                r#"(
    format: "reyvec-space",
    version: 1,
    camera: Some((eye: (1.3, 1.1, 1.6), look_at: (0.0, 0.35, 0.0))),
    materials: [
        (name: "пол", color: (0.18, 0.19, 0.21), grid: true),
        (name: "белый", color: (1.0, 1.0, 1.0)),
    ],
    lamps: [(at: (1.5, 2.5, 2.0), color: (1.0, 1.0, 1.0), power: 6.0, range: 8.0)],
    objects: [(name: "пол", material: "пол", shape: Plane(normal: (0.0, 1.0, 0.0), offset: 0.0))],
    meshes: [(name: "ящик", {material} mesh: Model(file: "models/crate.glb"))],
)"#
            )
        };
        let scene = |material: &str| HeadlessScene {
            width: 320,
            height: 240,
            time: 0.0,
            shader_error: false,
            scene: DemoScene::Space,
            msaa: Msaa::X4,
            perceptual_edges: false,
            fill: crate::FillMode::default(),
            zoom: false,
            files: crate::UserFiles {
                space: Some(text(material).into()),
                space_dir: Some(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenes/3d").into()),
                ..Default::default()
            },
        };
        for (name, scale, no_ms) in [
            ("обычно", crate::SpaceScale::Full, false),
            ("без образцов MSAA", crate::SpaceScale::Full, true),
            ("разрешение 3D 50 %", crate::SpaceScale::Half, false),
        ] {
            SPACE_SCALE.set(scale);
            NO_MESH_MSAA.set(no_ms);
            let textured = render_headless(&options, &scene(""));
            let white = render_headless(&options, &scene("material: \"белый\","));
            SPACE_SCALE.set(crate::SpaceScale::Full);
            NO_MESH_MSAA.set(false);
            let (textured, white) = (textured.expect("кадр"), white.expect("кадр"));
            let (a, b) = (&textured.image.rgba, &white.image.rgba);
            // Пиксели ящика — где кадры расходятся.
            let mut sum = [0.0f64; 3];
            let mut lum = Vec::new();
            for (pa, pb) in a.chunks_exact(4).zip(b.chunks_exact(4)) {
                if pa[..3]
                    .iter()
                    .zip(&pb[..3])
                    .any(|(x, y)| x.abs_diff(*y) > 8)
                {
                    for k in 0..3 {
                        sum[k] += f64::from(pa[k]);
                    }
                    lum.push(
                        f64::from(pa[0]) * 0.3 + f64::from(pa[1]) * 0.6 + f64::from(pa[2]) * 0.1,
                    );
                }
            }
            let n = lum.len().max(1) as f64;
            let mean = sum.map(|v| v / n);
            let avg = lum.iter().sum::<f64>() / n;
            let spread = (lum.iter().map(|l| (l - avg) * (l - avg)).sum::<f64>() / n).sqrt();
            eprintln!(
                "{name}: пикселей ящика {}, средний цвет {mean:.0?}, разброс яркости {spread:.1}",
                lum.len()
            );
            assert!(lum.len() > 3000, "{name}: ящик в кадре");
            // Доски коричневые: красного заметно больше синего.
            assert!(mean[0] > mean[2] * 1.4, "{name}: цвет {mean:?}");
            // Рамка темнее досок: текстура, а не ровный цвет.
            assert!(spread > 12.0, "{name}: разброс {spread}");
        }
        assert_eq!(validation_error_count(), errors, "ошибки валидации");
    }

    /// Сцена «большой мир» (8.9–8.11): город 400 м помещается в пределы шейдера, кадр
    /// рисуется без ошибок Vulkan, а сдвиг камеры на 2 см почти не меняет далёкое
    /// (нет мерцания тонких вещей вдали).
    #[test]
    #[ignore = "нужен драйвер Vulkan"]
    fn world_scene_is_steady() {
        let options = GpuOptions {
            validation: true,
            gpu: None,
        };
        let errors = validation_error_count();
        let text = include_str!("../../../scenes/3d/world.rspace");
        let shot = |text: &str| {
            let scene = HeadlessScene {
                width: 640,
                height: 360,
                time: 1.0,
                shader_error: false,
                scene: DemoScene::Space,
                msaa: Msaa::X4,
                perceptual_edges: false,
                fill: crate::FillMode::default(),
                zoom: false,
                files: crate::UserFiles {
                    space: Some(text.into()),
                    ..Default::default()
                },
            };
            render_headless(&options, &scene).expect("кадр")
        };
        let frame = shot(text);
        let eye = "eye: (-30.0, 38.0,";
        assert!(text.contains(eye), "камера сцены на своём месте");
        let moved = shot(&text.replace(eye, "eye: (-29.98, 38.0,"));
        assert_eq!(validation_error_count(), errors, "ошибки валидации");
        let stats = frame.space_stats.as_ref().expect("числа сцены 3D");
        eprintln!(
            "мир: в кадре объектов {}, слов {}, {:?}, движется {}, процессор {:.2} + {:.2} мс, краёв {:?}",
            stats.objects,
            stats.words,
            stats.frame,
            stats.moving,
            stats.build_ms,
            stats.pack_ms,
            stats.edge_pixels
        );
        if let Some(t) = &frame.gpu_timings {
            eprintln!("мир: {}", t.describe());
        }
        // Сколько работы у лучей (события, на любой видеокарте те же).
        SPACE_COUNTERS.set(true);
        let counted = shot(text);
        SPACE_COUNTERS.set(false);
        let rays = counted.space_stats.expect("счётчики").rays.expect("лучи");
        for (c, name) in rays.iter().zip(crate::counters::RAY_PASS_NAMES) {
            eprintln!(
                "мир, {name}: шагов {}, расчётов сцены {}, предметов {}, форм {}, примитивов {}",
                c.steps, c.scene, c.objects, c.forms, c.prims
            );
        }
        if let Ok(dir) = std::env::var("REYVEC_PATH_DUMP") {
            let _ = std::fs::write(format!("{dir}/world.rgba"), &frame.image.rgba);
            let _ = std::fs::write(format!("{dir}/world-moved.rgba"), &moved.image.rgba);
        }
        assert_eq!(stats.dropped, 0);
        assert!(stats.overflow.is_none());
        let pixels = (frame.image.width * frame.image.height) as usize;
        let jumps = frame
            .image
            .rgba
            .chunks_exact(4)
            .zip(moved.image.rgba.chunks_exact(4))
            .filter(|(x, y)| x[..3].iter().zip(&y[..3]).any(|(p, q)| p.abs_diff(*q) > 48))
            .count();
        eprintln!("мир: при сдвиге камеры на 2 см скачут {jumps} пикселей из {pixels}");
        // Сейчас скачет 0,07 % (головки фонарей мельче пикселя); при 1920×1080 — 0,06 %.
        assert!(
            jumps * 500 <= pixels,
            "даль мерцает: {jumps} пикселей из {pixels}"
        );
    }

    /// Сцена «выставка» (итог этапа 8): всё, что умеет быстрый режим 3D, в одном кадре —
    /// формы SDF, модели форм, модели glTF с текстурой, зеркало, глянец, свечение, солнце
    /// и лампы. Кадр рисуется без ошибок Vulkan и не пуст.
    #[test]
    #[ignore = "нужен драйвер Vulkan"]
    fn showroom_scene_renders() {
        let options = GpuOptions {
            validation: true,
            gpu: None,
        };
        let errors = validation_error_count();
        let scene = HeadlessScene {
            width: 640,
            height: 360,
            time: 1.0,
            shader_error: false,
            scene: DemoScene::Space,
            msaa: Msaa::X4,
            perceptual_edges: false,
            fill: crate::FillMode::default(),
            zoom: false,
            files: crate::UserFiles {
                space: Some(include_str!("../../../scenes/3d/showroom.rspace").into()),
                space_dir: Some(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenes/3d").into()),
                ..Default::default()
            },
        };
        GLOW.set(true);
        let frame = render_headless(&options, &scene);
        GLOW.set(false);
        let frame = frame.expect("кадр");
        assert_eq!(validation_error_count(), errors, "ошибки валидации");
        let stats = frame.space_stats.as_ref().expect("числа сцены 3D");
        eprintln!(
            "выставка: в кадре объектов {}, {:?}, процессор {:.2} + {:.2} мс",
            stats.objects, stats.frame, stats.build_ms, stats.pack_ms
        );
        if let Some(t) = &frame.gpu_timings {
            eprintln!("выставка: {}", t.describe());
        }
        if let Ok(dir) = std::env::var("REYVEC_PATH_DUMP") {
            let _ = std::fs::write(format!("{dir}/showroom.rgba"), &frame.image.rgba);
        }
        assert_eq!(stats.dropped, 0);
        assert!(stats.overflow.is_none());
        assert_eq!(stats.frame.proxies, 3, "у трёх моделей glTF свои тени");
        let mut colors: Vec<[u8; 3]> = frame
            .image
            .rgba
            .chunks_exact(4)
            .map(|p| [p[0] / 32, p[1] / 32, p[2] / 32])
            .collect();
        colors.sort_unstable();
        colors.dedup();
        assert!(colors.len() > 40, "цветов {}", colors.len());
    }

    /// Холмы (10.14): земля картой высот лучом по пирамиде максимумов. Кадр без ошибок
    /// Vulkan; низ кадра — земля, верх — небо; по склонам разные материалы и тени холмов.
    #[test]
    #[ignore = "нужен драйвер Vulkan"]
    fn hills_terrain_renders() {
        let options = GpuOptions {
            validation: true,
            gpu: None,
        };
        let errors = validation_error_count();
        let scene = HeadlessScene {
            width: 320,
            height: 180,
            time: 1.0,
            shader_error: false,
            scene: DemoScene::Space,
            msaa: Msaa::X4,
            perceptual_edges: false,
            fill: crate::FillMode::default(),
            zoom: false,
            files: crate::UserFiles {
                space: Some(include_str!("../../../scenes/3d/hills.rspace").into()),
                space_dir: Some(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenes/3d").into()),
                ..Default::default()
            },
        };
        let frame = render_headless(&options, &scene).expect("кадр");
        assert_eq!(validation_error_count(), errors, "ошибки валидации");
        let stats = frame.space_stats.as_ref().expect("числа сцены 3D");
        assert!(stats.overflow.is_none());
        if let Some(t) = &frame.gpu_timings {
            eprintln!("холмы: {}", t.describe());
        }
        let (w, h) = (frame.image.width as usize, frame.image.height as usize);
        let px = |x: usize, y: usize| {
            let k = 4 * (y * w + x);
            [
                frame.image.rgba[k],
                frame.image.rgba[k + 1],
                frame.image.rgba[k + 2],
            ]
        };
        let sky = px(w / 2, 2);
        let differs = |c: [u8; 3]| (0..3).map(|i| c[i].abs_diff(sky[i]) as u32).sum::<u32>() > 24;
        // Нижняя треть — земля (не цвет неба), верхний край — небо.
        let ground = (2 * h / 3..h)
            .flat_map(|y| (0..w).map(move |x| (x, y)))
            .filter(|&(x, y)| differs(px(x, y)))
            .count();
        let bottom = (h - 2 * h / 3) * w;
        assert!(ground * 10 > bottom * 9, "земли внизу {ground} из {bottom}");
        assert!((0..w).all(|x| !differs(px(x, 0))), "вверху не небо");
        let mut colors: Vec<[u8; 3]> = (h / 3..h)
            .flat_map(|y| (0..w).map(move |x| (x, y)))
            .map(|(x, y)| px(x, y).map(|c| c / 16))
            .collect();
        colors.sort_unstable();
        colors.dedup();
        assert!(colors.len() > 30, "цветов земли {}", colors.len());
    }

    /// Сцена завода (8.7): больше 1000 объектов, те, что в кадре, помещаются в предел шейдера
    /// и буфер, кадр рисуется без ошибок проверки Vulkan. Время здесь не меряется
    /// (программная видеокарта) — его меряем на ПК.
    #[test]
    #[ignore = "нужен драйвер Vulkan"]
    fn factory_scene_fits() {
        let options = GpuOptions {
            validation: true,
            gpu: None,
        };
        let errors = validation_error_count();
        let scene = HeadlessScene {
            width: 320,
            height: 180,
            time: 1.0,
            shader_error: false,
            scene: DemoScene::Space,
            msaa: Msaa::X4,
            perceptual_edges: false,
            fill: crate::FillMode::default(),
            zoom: false,
            files: crate::UserFiles {
                space: Some(include_str!("../../../scenes/3d/factory.rspace").into()),
                space_dir: Some(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenes/3d").into()),
                ..Default::default()
            },
        };
        let frame = render_headless(&options, &scene).expect("кадр");
        let stats = frame.space_stats.expect("числа сцены 3D");
        eprintln!(
            "завод: в кадре объектов {}, слов {}, {:?}, движется {}, процессор {:.2} + {:.2} мс",
            stats.objects, stats.words, stats.frame, stats.moving, stats.build_ms, stats.pack_ms
        );
        assert!(stats.objects > 500, "объектов в кадре {}", stats.objects);
        assert_eq!(stats.dropped, 0);
        assert!(stats.overflow.is_none());
        assert_eq!(stats.frame.proxies, 96);
        // Не пустой кадр: пол, станки и ящики дают разные цвета.
        let mut colors: Vec<[u8; 3]> = frame
            .image
            .rgba
            .chunks_exact(4)
            .map(|p| [p[0] / 32, p[1] / 32, p[2] / 32])
            .collect();
        colors.sort_unstable();
        colors.dedup();
        assert!(colors.len() > 20, "цветов {}", colors.len());
        // Сетка по шарам (как до 8.8а) даёт ту же картинку: сетка меняет только то,
        // сколько объектов перебирает шаг луча, и чуть — длину шагов в пустоте.
        SPHERE_GRID.set(true);
        let spheres = render_headless(&options, &scene);
        SPHERE_GRID.set(false);
        let spheres = spheres.expect("кадр");
        for (how, f) in [("коробки", &frame), ("шары", &spheres)] {
            if let Some(t) = &f.gpu_timings {
                eprintln!("завод, сетка {how}: {}", t.describe());
            }
        }
        let differ = frame
            .image
            .rgba
            .chunks_exact(4)
            .zip(spheres.image.rgba.chunks_exact(4))
            .filter(|(x, y)| x[..3].iter().zip(&y[..3]).any(|(p, q)| p.abs_diff(*q) > 16))
            .count();
        let pixels = frame.image.rgba.len() / 4;
        eprintln!("завод: по коробкам и по шарам заметно различаются {differ} из {pixels} точек");
        assert!(
            differ * 200 < pixels,
            "различаются {differ} из {pixels} точек"
        );
        assert_eq!(validation_error_count(), errors, "ошибки валидации");
    }

    /// 8.16: в сцене «эффекты» светящиеся материалы дают ореол (стена рядом с неоновой
    /// трубкой со свечением светлее), а яркость выше белого не обрезается по каналам:
    /// самый яркий шар остаётся оранжевым, а не жёлтым пятном.
    #[test]
    #[ignore = "нужен драйвер Vulkan"]
    fn effects_scene_glows() {
        let options = GpuOptions {
            validation: true,
            gpu: None,
        };
        let errors = validation_error_count();
        let scene = HeadlessScene {
            width: 480,
            height: 270,
            time: 1.0,
            shader_error: false,
            scene: DemoScene::Space,
            msaa: Msaa::X4,
            perceptual_edges: false,
            fill: crate::FillMode::default(),
            zoom: false,
            files: crate::UserFiles {
                space: Some(include_str!("../../../scenes/3d/effects.rspace").into()),
                ..Default::default()
            },
        };
        GLOW.set(true);
        let on = render_headless(&options, &scene);
        GLOW.set(false);
        let off = render_headless(&options, &scene);
        let (on, off) = (
            on.expect("кадр со свечением"),
            off.expect("кадр без свечения"),
        );
        assert_eq!(validation_error_count(), errors, "ошибки валидации");
        if let Ok(dir) = std::env::var("REYVEC_PATH_DUMP") {
            let _ = std::fs::write(format!("{dir}/effects-on.rgba"), &on.image.rgba);
            let _ = std::fs::write(format!("{dir}/effects-off.rgba"), &off.image.rgba);
        }
        let (changed, worst, mean) = image_diff(&on.image, &off.image);
        let pixels = (on.image.width * on.image.height) as usize;
        eprintln!(
            "свечение 3D: отличается {changed} пикселей из {pixels}, наибольшая {worst}, в среднем {mean:.2}"
        );
        assert!(
            changed * 20 >= pixels,
            "свечение почти ничего не меняет: {changed}"
        );
        // Ореол только добавляет свет там, где кадр не ярче белого: темнее не становится
        // нигде, кроме мест ярче плеча перехода к белому (там канал может опуститься).
        let darker = on
            .image
            .rgba
            .chunks(4)
            .zip(off.image.rgba.chunks(4))
            .filter(|(a, b)| (0..3).all(|k| b[k] < 200) && (0..3).any(|k| a[k] + 2 < b[k]))
            .count();
        assert_eq!(darker, 0, "свечение затемнило {darker} пикселей");
    }

    /// Л1: блестящие материалы сцены «зеркала» отражают сцену (флажок «Отражения 3D»
    /// меняет заметную часть кадра), а сцена без блестящих с ним не меняется вовсе.
    #[test]
    #[ignore = "нужен драйвер Vulkan"]
    fn mirrors_reflect_the_scene() {
        let options = GpuOptions {
            validation: true,
            gpu: None,
        };
        let errors = validation_error_count();
        let scene = HeadlessScene {
            width: 320,
            height: 240,
            time: 1.0,
            shader_error: false,
            scene: DemoScene::Space,
            msaa: Msaa::X4,
            perceptual_edges: false,
            fill: crate::FillMode::default(),
            zoom: false,
            files: crate::UserFiles {
                space: Some(include_str!("../../../scenes/3d/mirrors.rspace").into()),
                ..Default::default()
            },
        };
        let on = render_headless(&options, &scene).expect("кадр с отражениями");
        REFLECTIONS.set(false);
        let off = render_headless(&options, &scene);
        REFLECTIONS.set(true);
        let off = off.expect("кадр без отражений");
        assert_eq!(validation_error_count(), errors, "ошибки валидации");
        // Зеркальная стена и хромовый шар занимают заметную часть кадра: отражение
        // меняет их сильно, пол — слабо.
        let (changed, worst, mean) = image_diff(&on.image, &off.image);
        let pixels = (on.image.width * on.image.height) as usize;
        eprintln!(
            "отражения: отличается {changed} пикселей из {pixels}, наибольшая {worst}, в среднем {mean:.2}"
        );
        assert!(
            changed * 5 >= pixels,
            "отражения почти ничего не меняют: {changed}"
        );
        assert!(worst >= 64, "отражения слабые: {worst}");
        // Размытые отражения (Л2): пол, тор и цилиндр шероховаты — без размытия их
        // отражения резкие, кадр заметно другой.
        GLOSSY.set(false);
        let sharp = render_headless(&options, &scene);
        GLOSSY.set(true);
        let sharp = sharp.expect("кадр с резкими отражениями");
        let (changed, worst, mean) = image_diff(&on.image, &sharp.image);
        eprintln!(
            "размытие отражений: отличается {changed} пикселей, наибольшая {worst}, в среднем {mean:.2}"
        );
        assert!(
            changed * 50 >= pixels,
            "размытие почти ничего не меняет: {changed}"
        );
        // Сцена без блестящих материалов с включёнными отражениями — кадр тот же: проход
        // не запускается.
        let plain = HeadlessScene {
            files: crate::UserFiles::default(),
            ..scene
        };
        let a = render_headless(&options, &plain).expect("кадр примера");
        REFLECTIONS.set(false);
        let b = render_headless(&options, &plain);
        REFLECTIONS.set(true);
        let (changed, _, _) = image_diff(&a.image, &b.expect("кадр примера без отражений").image);
        assert_eq!(changed, 0, "без блестящих материалов кадр не меняется");
    }

    /// Эталон 3D (путь ReSTIR, шаг 1): кадры копятся, картинка сцены «зеркала» по
    /// яркости близка к быстрому режиму (единицы света те же), а шума с накоплением
    /// становится меньше.
    #[test]
    #[ignore = "нужен драйвер Vulkan"]
    fn path_reference_converges() {
        let options = GpuOptions {
            validation: true,
            gpu: None,
        };
        let errors = validation_error_count();
        let scene = HeadlessScene {
            width: 160,
            height: 120,
            time: 1.0,
            shader_error: false,
            scene: DemoScene::Space,
            msaa: Msaa::X4,
            perceptual_edges: false,
            fill: crate::FillMode::default(),
            zoom: false,
            files: crate::UserFiles {
                space: Some(include_str!("../../../scenes/3d/mirrors.rspace").into()),
                ..Default::default()
            },
        };
        let fast = render_headless(&options, &scene).expect("кадр быстрого режима");
        let mut shots = Vec::new();
        for frames in [4, 16, 64] {
            PATH_FRAMES.set(frames);
            let shot = render_headless(&options, &scene);
            PATH_FRAMES.set(0);
            shots.push(shot.expect("кадр эталона"));
        }
        // Режим «качество»: без ReSTIR (один кадр) и с ним (восьмой кадр — запасы
        // прошлых кадров уже есть).
        PATH_DENOISE.set(false);
        LIVE_FRAMES.set(1);
        PATH_RESTIR.set(false);
        let live = render_headless(&options, &scene);
        PATH_RESTIR.set(true);
        LIVE_FRAMES.set(8);
        let restir = render_headless(&options, &scene);
        // Шумодав (шаг 5): восьмой кадр с памятью и размытием.
        PATH_DENOISE.set(true);
        let clean = render_headless(&options, &scene);
        LIVE_FRAMES.set(0);
        let live = live.expect("кадр режима «качество»");
        let restir = restir.expect("кадр режима «качество» с ReSTIR");
        let clean = clean.expect("кадр режима «качество» с шумодавом");
        assert_eq!(validation_error_count(), errors, "ошибки валидации");
        if let Ok(dir) = std::env::var("REYVEC_PATH_DUMP") {
            let named = [
                ("fast", &fast),
                ("p4", &shots[0]),
                ("p64", &shots[2]),
                ("live", &live),
                ("restir", &restir),
                ("clean", &clean),
            ];
            for (name, image) in named {
                let _ = std::fs::write(format!("{dir}/{name}.rgba"), &image.image.rgba);
            }
        }
        let brightness = |image: &FrameImage| {
            let sum: u64 = image
                .rgba
                .chunks(4)
                .map(|p| u64::from(p[0]) + u64::from(p[1]) + u64::from(p[2]))
                .sum();
            sum as f64 / (image.rgba.len() / 4 * 3) as f64
        };
        let (b_fast, b_ref) = (brightness(&fast.image), brightness(&shots[2].image));
        eprintln!("яркость: быстрый режим {b_fast:.1}, эталон {b_ref:.1}");
        assert!(b_ref > 10.0, "эталон чёрный: {b_ref}");
        assert!(
            (b_ref / b_fast - 1.0).abs() < 0.35,
            "эталон и быстрый режим слишком разные по яркости: {b_ref} и {b_fast}"
        );
        // Режим «качество» (шаг 2): один путь на пиксель — шумно, но в среднем тот же свет.
        let b_live = brightness(&live.image);
        eprintln!("яркость режима «качество»: {b_live:.1}");
        assert!(
            (b_live / b_ref - 1.0).abs() < 0.15,
            "режим «качество» и эталон разные по яркости: {b_live} и {b_ref}"
        );
        // ReSTIR DI (шаг 3): яркость та же (смещение небольшое). Шум — в зале с лампами
        // (restir_lamps_hall): здесь ламп две, и луч к каждой дешевле выбора.
        let b_restir = brightness(&restir.image);
        eprintln!("ReSTIR: яркость {b_restir:.1}");
        assert!(
            (b_restir / b_ref - 1.0).abs() < 0.15,
            "ReSTIR и эталон разные по яркости: {b_restir} и {b_ref}"
        );
        // Шумодав: яркость та же, а до эталона — в полтора раза ближе, чем шумный кадр.
        let b_clean = brightness(&clean.image);
        let (_, _, noisy) = image_diff(&restir.image, &shots[2].image);
        let (_, _, denoised) = image_diff(&clean.image, &shots[2].image);
        eprintln!(
            "шумодав: яркость {b_clean:.1}; отличие от эталона без него {noisy:.2}, с ним {denoised:.2}"
        );
        assert!(
            (b_clean / b_ref - 1.0).abs() < 0.1,
            "шумодав меняет яркость: {b_clean} и {b_ref}"
        );
        // Порог по отношению 1,3: с ReSTIR GI и шумный кадр уже заметно чище, а с R5д
        // (зеркала со своим запасом GI) шумный кадр чище ещё (7,1 → 6,6), так что
        // отношение падает, хотя кадр шумодава лучше (5,0 → 4,8). Поэтому ещё и сам кадр
        // шумодава: не дальше 5 от эталона (так было до R5д).
        assert!(
            denoised * 1.3 < noisy && denoised < 5.0,
            "шумодав почти не убирает шум: {noisy} и {denoised}"
        );
        // Шум: от 4 кадров к 16 картинка меняется сильнее, чем от 16 к 64.
        let (_, _, early) = image_diff(&shots[0].image, &shots[2].image);
        let (_, _, late) = image_diff(&shots[1].image, &shots[2].image);
        eprintln!("шум: 4 кадра против 64 — {early:.2}, 16 против 64 — {late:.2}");
        assert!(late < early, "накопление не убирает шум: {early} и {late}");
    }

    /// Кэш солнца в пути (R5е): в солнечной сцене «зеркала» кадр режима «качество» с кэшем
    /// тот же, что без него (карта решает только то, что знает точно), а в закрытом зале с
    /// лампами, где солнце везде за крышей, кадр тоже тот же, а лучей к солнцу нет.
    #[test]
    #[ignore = "нужен драйвер Vulkan"]
    fn path_sun_cache_keeps_picture() {
        let options = GpuOptions {
            validation: true,
            gpu: None,
        };
        let errors = validation_error_count();
        let scene = |space: &'static str| HeadlessScene {
            width: 160,
            height: 120,
            time: 1.0,
            shader_error: false,
            scene: DemoScene::Space,
            msaa: Msaa::X4,
            perceptual_edges: false,
            fill: crate::FillMode::default(),
            zoom: false,
            files: crate::UserFiles {
                space: Some(space.into()),
                ..Default::default()
            },
        };
        let mirrors = scene(include_str!("../../../scenes/3d/mirrors.rspace"));
        let hall = scene(include_str!("../../../scenes/3d/lamps.rspace"));
        LIVE_FRAMES.set(8);
        let mut shots = Vec::new();
        for cache in [false, true] {
            SUN_CACHE.set(cache);
            shots.push((
                render_headless(&options, &mirrors),
                render_headless(&options, &hall),
            ));
        }
        SUN_CACHE.set(false);
        LIVE_FRAMES.set(0);
        assert_eq!(validation_error_count(), errors, "ошибки валидации");
        let mut shots = shots
            .into_iter()
            .map(|(m, h)| (m.expect("кадр «зеркал»"), h.expect("кадр зала")));
        let (plain, cached) = (shots.next().unwrap(), shots.next().unwrap());
        if let Ok(dir) = std::env::var("REYVEC_PATH_DUMP") {
            let _ = std::fs::write(format!("{dir}/sun-plain.rgba"), &plain.0.image.rgba);
            let _ = std::fs::write(format!("{dir}/sun-cached.rgba"), &cached.0.image.rgba);
        }
        let (changed, worst, mean) = image_diff(&plain.0.image, &cached.0.image);
        let path_ms = |image: &HeadlessImage| {
            image
                .gpu_timings
                .as_ref()
                .and_then(|t| t.passes.iter().find(|p| p.name == "путь 3D").map(|p| p.ms))
        };
        let (_, _, hall_mean) = image_diff(&plain.1.image, &cached.1.image);
        eprintln!(
            "кэш солнца в пути: «зеркала» — точек другого цвета {changed}, сильнее всего {worst}, в среднем {mean:.3}; зал — в среднем {hall_mean:.3}, путь {:?} → {:?} мс",
            path_ms(&plain.1),
            path_ms(&cached.1)
        );
        assert!(mean < 0.5, "кэш солнца меняет кадр «зеркал»: {mean}");
        assert!(hall_mean < 0.5, "кэш солнца меняет кадр зала: {hall_mean}");
        // Время только печатается: на lavapipe под нагрузкой соседних тестов оно скачет
        // (зал 160×120 один: 23,8 → 18,4 мс), а ускорение мерит 5080.
    }

    #[test]
    #[ignore = "нужен драйвер Vulkan"]
    fn wall_seams_have_no_bright_dots() {
        // Замечание Романа после R5в: «на стыках стен мерцание, белые точки». Низ стены у
        // пола брал нормаль с полом вместе (наклон поля с плоскостью), смотрел вверх и
        // светился под лампами, как пол, но цветом стены — по светлой точке на каждой
        // ступеньке стыка, в режиме «качество» (в быстром их прятали лучи краёв). Угол зала
        // с ламп, только прямой свет ко всем лампам без ReSTIR — кадр без шума: светлых
        // точек ярче соседей быть не должно.
        let options = GpuOptions {
            validation: true,
            gpu: None,
        };
        let errors = validation_error_count();
        let (width, height) = (320usize, 240usize);
        let scene = HeadlessScene {
            width: width as u32,
            height: height as u32,
            time: 1.0,
            shader_error: false,
            scene: DemoScene::Space,
            msaa: Msaa::X4,
            perceptual_edges: false,
            fill: crate::FillMode::default(),
            zoom: false,
            files: crate::UserFiles {
                space: Some(
                    include_str!("../../../scenes/3d/lamps.rspace")
                        .replace(
                            "camera: Some((eye: (6.0, 2.2, 4.5), look_at: (-2.0, 1.0, -2.0))),",
                            "camera: Some((eye: (3.5, 1.4, 1.5), look_at: (8.15, 1.6, 6.15))),",
                        )
                        .into(),
                ),
                ..Default::default()
            },
        };
        PATH_BOUNCES.set(0);
        PATH_RESTIR.set(false);
        PATH_GI.set(false);
        PATH_CACHE.set(false);
        PATH_DENOISE.set(false);
        LIVE_FRAMES.set(1);
        let shot = render_headless(&options, &scene);
        LIVE_FRAMES.set(0);
        PATH_DENOISE.set(true);
        PATH_CACHE.set(true);
        PATH_GI.set(true);
        PATH_RESTIR.set(true);
        PATH_BOUNCES.set(crate::path_ref::PATH_BOUNCES);
        let shot = shot.expect("кадр режима «качество»");
        assert_eq!(validation_error_count(), errors, "ошибки валидации");
        if let Ok(dir) = std::env::var("REYVEC_PATH_DUMP") {
            let _ = std::fs::write(format!("{dir}/seams.rgba"), &shot.image.rgba);
        }
        let lum = |x: usize, y: usize| {
            let p = &shot.image.rgba[(y * width + x) * 4..];
            (u32::from(p[0]) + u32::from(p[1]) + u32::from(p[2])) / 3
        };
        // Светлее срединного из квадрата 5×5 вокруг больше чем на 12 ступеней.
        let mut dots = Vec::new();
        // Верх кадра с лампами (их шары ярче всего вокруг) не смотрим: стыки внизу.
        for y in height / 3..height - 2 {
            for x in 2..width - 2 {
                let mut around: Vec<u32> =
                    (0..25).map(|k| lum(x + k % 5 - 2, y + k / 5 - 2)).collect();
                around.sort_unstable();
                if lum(x, y) > around[12] + 12 {
                    dots.push((x, y));
                }
            }
        }
        println!(
            "светлых точек: {} {:?}",
            dots.len(),
            &dots[..dots.len().min(12)]
        );
        assert!(dots.is_empty(), "светлые точки на стыках: {dots:?}");
    }

    /// ReSTIR DI (путь ReSTIR, шаг 3) в зале с 48 лампами, только прямой свет (без
    /// отскоков: их шум заслонил бы разницу): запасы прошлых кадров убирают шум (восьмой
    /// кадр ближе к эталону, чем первый), потемнения нет, ошибок валидации нет.
    #[test]
    #[ignore = "нужен драйвер Vulkan"]
    fn restir_lamps_hall() {
        let options = GpuOptions {
            validation: true,
            gpu: None,
        };
        let errors = validation_error_count();
        let scene = HeadlessScene {
            width: 160,
            height: 120,
            time: 1.0,
            shader_error: false,
            scene: DemoScene::Space,
            msaa: Msaa::X4,
            perceptual_edges: false,
            fill: crate::FillMode::default(),
            zoom: false,
            files: crate::UserFiles {
                space: Some(include_str!("../../../scenes/3d/lamps.rspace").into()),
                ..Default::default()
            },
        };
        PATH_BOUNCES.set(0);
        PATH_DENOISE.set(false);
        PATH_FRAMES.set(32);
        let reference = render_headless(&options, &scene);
        PATH_FRAMES.set(0);
        let mut shots = Vec::new();
        for (frames, restir) in [(1, false), (1, true), (8, true)] {
            LIVE_FRAMES.set(frames);
            PATH_RESTIR.set(restir);
            shots.push(render_headless(&options, &scene));
        }
        LIVE_FRAMES.set(0);
        PATH_RESTIR.set(true);
        PATH_DENOISE.set(true);
        PATH_BOUNCES.set(crate::path_ref::PATH_BOUNCES);
        let reference = reference.expect("кадр эталона");
        let shots: Vec<_> = shots
            .into_iter()
            .map(|s| s.expect("кадр режима «качество»"))
            .collect();
        assert_eq!(validation_error_count(), errors, "ошибки валидации");
        if let Ok(dir) = std::env::var("REYVEC_PATH_DUMP") {
            let named = [
                ("hall-ref", &reference),
                ("hall-plain", &shots[0]),
                ("hall-restir1", &shots[1]),
                ("hall-restir8", &shots[2]),
            ];
            for (name, image) in named {
                let _ = std::fs::write(format!("{dir}/{name}.rgba"), &image.image.rgba);
            }
        }
        let brightness = |image: &FrameImage| {
            let sum: u64 = image
                .rgba
                .chunks(4)
                .map(|p| u64::from(p[0]) + u64::from(p[1]) + u64::from(p[2]))
                .sum();
            sum as f64 / (image.rgba.len() / 4 * 3) as f64
        };
        let b_ref = brightness(&reference.image);
        let noise: Vec<f64> = shots
            .iter()
            .map(|s| image_diff(&s.image, &reference.image).2)
            .collect();
        let bright: Vec<f64> = shots.iter().map(|s| brightness(&s.image)).collect();
        eprintln!(
            "зал: яркость эталона {b_ref:.1}; без ReSTIR {:.1} (отличие {:.2}), ReSTIR кадр 1 {:.1} ({:.2}), кадр 8 {:.1} ({:.2})",
            bright[0], noise[0], bright[1], noise[1], bright[2], noise[2]
        );
        assert!(b_ref > 10.0, "зал чёрный: {b_ref}");
        assert!(
            (bright[0] / b_ref - 1.0).abs() < 0.1,
            "кадр без ReSTIR и эталон разные по яркости: {} и {b_ref}",
            bright[0]
        );
        // Шумный кадр ReSTIR чуть темнее: яркие точки обрезаются при выводе (выбор света
        // без смещения — проверено накоплением). Заметно темнее — смещение запасов.
        assert!(
            bright[2] > b_ref * 0.85,
            "ReSTIR темнеет: {} при эталоне {b_ref}",
            bright[2]
        );
        assert!(
            noise[2] < noise[1],
            "запасы прошлых кадров не убирают шум: {} и {}",
            noise[1],
            noise[2]
        );
        // Весь свет (с отскоками) с ReSTIR и шумодавом: яркость как у эталона.
        PATH_FRAMES.set(32);
        let full = render_headless(&options, &scene);
        PATH_FRAMES.set(0);
        LIVE_FRAMES.set(16);
        let clean = render_headless(&options, &scene);
        LIVE_FRAMES.set(0);
        let (full, clean) = (
            full.expect("кадр эталона"),
            clean.expect("кадр с шумодавом"),
        );
        assert_eq!(validation_error_count(), errors, "ошибки валидации");
        if let Ok(dir) = std::env::var("REYVEC_PATH_DUMP") {
            for (name, image) in [("hall-full", &full), ("hall-clean", &clean)] {
                let _ = std::fs::write(format!("{dir}/{name}.rgba"), &image.image.rgba);
            }
        }
        let (b_full, b_clean) = (brightness(&full.image), brightness(&clean.image));
        let (_, _, off) = image_diff(&clean.image, &full.image);
        eprintln!("зал целиком: эталон {b_full:.1}, шумодав {b_clean:.1}, отличие {off:.2}");
        assert!(
            (b_clean / b_full - 1.0).abs() < 0.15,
            "шумодав в зале меняет яркость: {b_clean} и {b_full}"
        );
        // ReSTIR GI (шаг 4): без шумодава, восьмой кадр — отражённый свет из запасов ближе к
        // эталону, чем один путь на пиксель, и не темнее.
        PATH_DENOISE.set(false);
        LIVE_FRAMES.set(8);
        PATH_GI.set(false);
        let plain = render_headless(&options, &scene);
        PATH_GI.set(true);
        let gi = render_headless(&options, &scene);
        LIVE_FRAMES.set(0);
        PATH_DENOISE.set(true);
        let (plain, gi) = (
            plain.expect("кадр без ReSTIR GI"),
            gi.expect("кадр с ReSTIR GI"),
        );
        assert_eq!(validation_error_count(), errors, "ошибки валидации");
        if let Ok(dir) = std::env::var("REYVEC_PATH_DUMP") {
            for (name, image) in [("hall-nogi", &plain), ("hall-gi", &gi)] {
                let _ = std::fs::write(format!("{dir}/{name}.rgba"), &image.image.rgba);
            }
        }
        let (b_plain, b_gi) = (brightness(&plain.image), brightness(&gi.image));
        let (_, _, off_plain) = image_diff(&plain.image, &full.image);
        let (_, _, off_gi) = image_diff(&gi.image, &full.image);
        eprintln!(
            "ReSTIR GI: яркость без него {b_plain:.1} (отличие {off_plain:.2}), с ним {b_gi:.1} ({off_gi:.2})"
        );
        assert!(
            b_gi > b_full * 0.85 && b_gi < b_full * 1.15,
            "ReSTIR GI меняет яркость: {b_gi} при эталоне {b_full}"
        );
        assert!(
            off_gi < off_plain,
            "ReSTIR GI не убирает шум: {off_plain} и {off_gi}"
        );
        // Кэш света (шаг 5б): с шумодавом, 16-й кадр — яркость как у эталона, а путь
        // дешевле (время прохода «путь 3D» печатается, если видеокарта его замеряет).
        LIVE_FRAMES.set(16);
        PATH_CACHE.set(false);
        let uncached = render_headless(&options, &scene);
        PATH_CACHE.set(true);
        LIVE_FRAMES.set(0);
        let uncached = uncached.expect("кадр без кэша света");
        assert_eq!(validation_error_count(), errors, "ошибки валидации");
        if let Ok(dir) = std::env::var("REYVEC_PATH_DUMP") {
            let _ = std::fs::write(format!("{dir}/hall-nocache.rgba"), &uncached.image.rgba);
        }
        let path_ms = |image: &HeadlessImage| {
            image
                .gpu_timings
                .as_ref()
                .and_then(|t| t.passes.iter().find(|p| p.name == "путь 3D").map(|p| p.ms))
        };
        let b_uncached = brightness(&uncached.image);
        let (_, _, off_uncached) = image_diff(&uncached.image, &full.image);
        eprintln!(
            "кэш света: без него {b_uncached:.1} (отличие {off_uncached:.2}, путь {:?} мс), с ним {b_clean:.1} ({off:.2}, путь {:?} мс)",
            path_ms(&uncached),
            path_ms(&clean)
        );
        assert!(
            (b_uncached / b_full - 1.0).abs() < 0.15,
            "без кэша света другая яркость: {b_uncached} и {b_full}"
        );
        // Время прохода только печатается: на lavapipe в CI тесты идут рядом на тех же
        // ядрах, и замер по часам скачет сильнее самой разницы (бывало 72 мс с кэшем против 67 без него).
        // Ускорение мерит 5080 (docs/roadmap/etap-8-masshtab.md, R5б).
        // Отскок ReSTIR GI у одного пикселя из 4: яркость та же, путь дешевле.
        LIVE_FRAMES.set(16);
        PATH_GI_QUARTER.set(false);
        let every = render_headless(&options, &scene);
        PATH_GI_QUARTER.set(true);
        LIVE_FRAMES.set(0);
        let every = every.expect("кадр с отскоком у каждого пикселя");
        assert_eq!(validation_error_count(), errors, "ошибки валидации");
        if let Ok(dir) = std::env::var("REYVEC_PATH_DUMP") {
            let _ = std::fs::write(format!("{dir}/hall-gi-every.rgba"), &every.image.rgba);
        }
        let b_every = brightness(&every.image);
        let (_, _, off_every) = image_diff(&every.image, &full.image);
        eprintln!(
            "отскок GI у каждого: {b_every:.1} (отличие {off_every:.2}, путь {:?} мс); у 1 из 4: {b_clean:.1} ({off:.2}, путь {:?} мс)",
            path_ms(&every),
            path_ms(&clean)
        );
        assert!(
            (b_clean / b_every - 1.0).abs() < 0.05,
            "отскок у 1 из 4 меняет яркость: {b_clean} и {b_every}"
        );
        // Время прохода только печатается: на lavapipe в CI тесты идут рядом на тех же
        // ядрах, и замер по часам скачет сильнее самой разницы (бывало и наоборот).
        // Ускорение мерит 5080 (docs/roadmap/etap-8-masshtab.md, R5в).
    }

    /// Модели стенда IsoClay кирпичами со своими списками (С.0ж) рисуются так же, как
    /// деталями-предметами, а примитивов на расчёт сцены считается в разы меньше. Растение
    /// (310 правок, плавные швы) и механизм (316, гранёный) рядом.
    #[test]
    #[ignore = "нужен драйвер Vulkan"]
    fn bricked_models_keep_the_frame() {
        let options = GpuOptions {
            validation: true,
            gpu: None,
        };
        let text = r#"(format: "reyvec-space", version: 1,
            camera: Some((eye: (0.4, 1.6, 3.2), look_at: (0.0, 0.9, 0.0))),
            materials: [(name: "м", color: (0.6, 0.55, 0.5)), (name: "пол", color: (0.3, 0.3, 0.3))],
            objects: [
                (name: "пол", material: "пол", shape: Plane(normal: (0.0, 1.0, 0.0), offset: 0.0)),
                (name: "растение", material: "м", at: (-1.1, 0.0, 0.0), shape: Use(model: "bench/растение")),
                (name: "механизм", material: "м", at: (1.1, 0.0, 0.0), shape: Use(model: "bench/механизм")),
            ])"#;
        let scene = HeadlessScene {
            width: 320,
            height: 240,
            time: 0.0,
            shader_error: false,
            scene: DemoScene::Space,
            msaa: Msaa::X4,
            perceptual_edges: false,
            fill: crate::FillMode::default(),
            zoom: false,
            files: crate::UserFiles {
                space: Some(text.into()),
                space_dir: Some(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenes/3d").into()),
                ..Default::default()
            },
        };
        let errors = validation_error_count();
        let flags = crate::space::shape_flags_lock();
        SPACE_COUNTERS.set(true);
        let parts = render_headless(&options, &scene);
        // Кадр рисуется в этом потоке: переключаем кирпичи только в нём.
        let forced = reyvec_sdf::brick_lists::force_in_thread(true);
        let bricks = render_headless(&options, &scene);
        drop(forced);
        drop(flags);
        SPACE_COUNTERS.set(false);
        assert_eq!(validation_error_count(), errors, "ошибки проверки Vulkan");
        let parts = parts.expect("кадр с деталями-предметами");
        let bricks = bricks.expect("кадр с кирпичами");
        let (changed, worst, mean) = image_diff(&parts.image, &bricks.image);
        eprintln!(
            "кирпичи: отличается {changed} пикселей, наибольшая {worst}, в среднем {mean:.2}"
        );
        // Форма та же, но шаги луча другой длины, и луч останавливается в другой точке в
        // пределах точности попадания: на тонких деталях (рёбра мотора, листья) меняются
        // отдельные точки, как у деталей-предметов (на стенде 2026-12-15 — 1,2 % кадра,
        // в среднем 0,22 ступени).
        let pixels = (parts.image.width * parts.image.height) as usize;
        assert!(
            changed * 50 <= pixels && mean < 0.5,
            "кирпичи: {changed} пикселей, {mean}"
        );
        let prims = |image: &HeadlessImage| {
            let rays = image.space_stats.expect("счётчики").rays.expect("лучи");
            let c = rays[crate::counters::PASS_MARCH];
            c.prims as f64 / c.scene.max(1) as f64
        };
        let (p_parts, p_bricks) = (prims(&parts), prims(&bricks));
        eprintln!("примитивов на расчёт сцены: детали {p_parts:.2}, кирпичи {p_bricks:.2}");
        assert!(
            p_bricks * 3.0 < p_parts,
            "кирпичи считают {p_bricks:.2} примитива, детали {p_parts:.2}"
        );
    }

    /// Поле, посчитанное видеокартой по модели кирпичами (`sdf_object`, `bricks_cell`), совпадает с
    /// процессором (`brick_lists::packed_distance`).
    #[test]
    #[ignore = "нужен драйвер Vulkan"]
    fn baked_field_matches_cpu_on_bricked_model() {
        use reyvec_sdf::field3d::{FIELD_LEVELS, band, level_step, round_half, solid_distance};
        let options = GpuOptions {
            validation: true,
            gpu: None,
        };
        let text = r#"(format: "reyvec-space", version: 1,
            camera: Some((eye: (1.6, 1.4, 1.8), look_at: (0.0, 1.0, 0.0))),
            materials: [(name: "м", color: (0.5, 0.5, 0.5))],
            objects: [(name: "растение", material: "м", shape: Use(model: "bench/растение"))])"#;
        let dir = std::path::PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenes/3d"));
        let scene = HeadlessScene {
            width: 160,
            height: 90,
            time: 0.0,
            shader_error: false,
            scene: DemoScene::Space,
            msaa: Msaa::Off,
            perceptual_edges: false,
            fill: crate::FillMode::default(),
            zoom: false,
            files: crate::UserFiles {
                space: Some(text.into()),
                space_dir: Some(dir.clone()),
                ..Default::default()
            },
        };
        let errors = validation_error_count();
        let flags = crate::space::shape_flags_lock();
        let forced = reyvec_sdf::brick_lists::force_in_thread(true);
        let img = render_headless(&options, &scene);
        let space = reyvec_space::SpaceScene::parse_in(text, Some(&dir)).unwrap();
        let frame = space.frame(0.0);
        let programs = crate::space::field_programs(&frame, &space.materials);
        drop(forced);
        drop(flags);
        let img = img.expect("кадр без окна");
        assert_eq!(validation_error_count(), errors, "ошибки проверки Vulkan");
        assert!(
            programs.iter().any(|p| p.bricked),
            "растение кирпичами: {} программ",
            programs.len()
        );
        let field = img.field.expect("поле считалось");
        let size = field.window.size;
        let mut seed = 11u32;
        let mut rnd = |n: i32| {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            (seed % n as u32) as i32
        };
        let mut near_surface = 0;
        for _ in 0..40000 {
            let level = rnd(2) as usize % FIELD_LEVELS;
            let w = field.window.corners[level] + glam::IVec3::new(rnd(size), rnd(size), rnd(size));
            let step = level_step(level);
            let b = band(level);
            let cpu = round_half(solid_distance(&programs, w.as_vec3() * step, b).clamp(-b, b));
            let gpu = field.value(level, w);
            assert!(
                (cpu - gpu).abs() <= 1e-3 + cpu.abs() / 1024.0,
                "слой {level}, точка {w}: процессор {cpu}, видеокарта {gpu}"
            );
            if cpu.abs() < b {
                near_surface += 1;
            }
        }
        assert!(near_surface > 200, "точек у поверхности: {near_surface}");
    }

    /// Склад из стеллажей по 59 деталей рисуется тремя способами: детали — отдельные
    /// предметы сетки отсева (как обычно), одним предметом с границами частей (М.1) и
    /// одним предметом без границ. Картинка та же, а деталей на расчёт сцены считается
    /// всё меньше. Флажки меняются в одном тесте, чтобы тесты не мешали друг другу.
    #[test]
    #[ignore = "нужен драйвер Vulkan"]
    fn warehouse_parts_keep_the_frame() {
        use reyvec_sdf::shape3d::{PART_BOUNDS, SPLIT_PARTS};
        use std::sync::atomic::Ordering;
        let options = GpuOptions {
            validation: true,
            gpu: None,
        };
        let errors = validation_error_count();
        let scene = HeadlessScene {
            width: 320,
            height: 240,
            time: 0.0,
            shader_error: false,
            scene: DemoScene::Space,
            msaa: Msaa::X4,
            perceptual_edges: false,
            fill: crate::FillMode::default(),
            zoom: false,
            files: crate::UserFiles {
                space: Some(include_str!("../../../scenes/3d/warehouse.rspace").into()),
                space_dir: Some(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenes/3d").into()),
                ..Default::default()
            },
        };
        let flags = crate::space::shape_flags_lock();
        SPACE_COUNTERS.set(true);
        let split = render_headless(&options, &scene);
        SPHERES_ONLY.set(true);
        let spheres = render_headless(&options, &scene);
        SPHERES_ONLY.set(false);
        SPLIT_PARTS.store(false, Ordering::Relaxed);
        let bounds = render_headless(&options, &scene);
        PART_BOUNDS.store(false, Ordering::Relaxed);
        let whole = render_headless(&options, &scene);
        PART_BOUNDS.store(true, Ordering::Relaxed);
        SPLIT_PARTS.store(true, Ordering::Relaxed);
        drop(flags);
        SPACE_COUNTERS.set(false);
        let split = split.expect("кадр с деталями-предметами");
        let spheres = spheres.expect("кадр с деталями только по шарам");
        let bounds = bounds.expect("кадр с границами");
        let whole = whole.expect("кадр без границ");
        // Без границ шаги луча те же, отличий почти нет.
        let (changed, worst, _) = image_diff(&bounds.image, &whole.image);
        eprintln!("без границ: отличается {changed} пикселей, наибольшая {worst}");
        assert!(
            changed <= 20 && worst <= 8,
            "без границ: {changed} пикселей, {worst}"
        );
        // Детали-предметы меняют длину шагов (сетка знает каждую деталь), и луч
        // останавливается в другой точке в пределах точности попадания: на стыках
        // деталей меняются отдельные точки, не больше 0,5 % кадра.
        let (changed, worst, mean) = image_diff(&bounds.image, &split.image);
        eprintln!(
            "детали-предметы: отличается {changed} пикселей, наибольшая {worst}, в среднем {mean:.2}"
        );
        let pixels = (split.image.width * split.image.height) as usize;
        assert!(
            changed * 200 <= pixels && mean < 0.5,
            "детали-предметы: {changed} пикселей, {mean}"
        );
        let prims = |image: &HeadlessImage| {
            let rays = image.space_stats.expect("счётчики").rays.expect("лучи");
            let c = rays[crate::counters::PASS_MARCH];
            (c.prims, c.scene)
        };
        let per = |(p, s): (u64, u64)| p as f64 / s.max(1) as f64;
        let (p_split, p_bounds, p_whole) = (prims(&split), prims(&bounds), prims(&whole));
        eprintln!(
            "примитивов на расчёт сцены: детали-предметы {:.1}, с границами {:.1}, без {:.1}",
            per(p_split),
            per(p_bounds),
            per(p_whole)
        );
        // Коробки предметов (М.1в): вдали от предмета шаг берёт расстояние до коробки, а
        // не до шара, — шаги длиннее, и, как у деталей-предметов, на стыках деталей луч
        // останавливается в другой точке в пределах точности попадания.
        let (changed, worst, mean) = image_diff(&split.image, &spheres.image);
        eprintln!(
            "коробки предметов: отличается {changed} пикселей, наибольшая {worst}, в среднем {mean:.2}"
        );
        let pixels = (split.image.width * split.image.height) as usize;
        assert!(
            changed * 200 <= pixels && mean < 0.5,
            "коробки: {changed} пикселей, {mean}"
        );
        for (n, i) in [
            ("детали", &split),
            ("детали по шарам", &spheres),
            ("границы", &bounds),
            ("без", &whole),
        ] {
            let rays = i.space_stats.expect("счётчики").rays.expect("лучи");
            let row: Vec<_> = rays
                .iter()
                .zip(crate::counters::RAY_PASS_NAMES)
                .map(|(c, name)| {
                    format!(
                        "{name} {}/{}/{}/{}/{}",
                        c.steps, c.scene, c.objects, c.forms, c.prims
                    )
                })
                .collect();
            eprintln!(
                "{n}: шаги/сцены/предметы/формы/примитивы {}",
                row.join(", ")
            );
        }
        assert!(p_bounds.0 * 2 < p_whole.0, "{p_bounds:?} из {p_whole:?}");
        assert!(per(p_split) < per(p_bounds), "{p_split:?} и {p_bounds:?}");
        let p_spheres = prims(&spheres);
        assert!(p_split.0 < p_spheres.0, "{p_split:?} и {p_spheres:?}");
        assert_eq!(validation_error_count(), errors, "ошибки валидации");
    }

    /// Тени через RT-ядра (опыт Р1) на заводе: картинка почти та же, что с сеткой
    /// отсева, без ошибок Vulkan; со счётчиками видно, сколько вычислений сцены у лучей
    /// тени было и стало. Без ray query у видеокарты флажок неактивен, и тест только
    /// проверяет это.
    #[test]
    #[ignore = "нужен драйвер Vulkan"]
    fn factory_rt_shadows_match_grid() {
        let options = GpuOptions {
            validation: true,
            gpu: None,
        };
        let errors = validation_error_count();
        let scene = HeadlessScene {
            width: 960,
            height: 540,
            time: 1.0,
            shader_error: false,
            scene: DemoScene::Space,
            msaa: Msaa::X4,
            perceptual_edges: false,
            fill: crate::FillMode::default(),
            zoom: false,
            files: crate::UserFiles {
                space: Some(include_str!("../../../scenes/3d/factory.rspace").into()),
                space_dir: Some(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenes/3d").into()),
                ..Default::default()
            },
        };
        let render = |rt: bool, counted: bool| {
            SPACE_RT.set(rt);
            SPACE_COUNTERS.set(counted);
            let frame = render_headless(&options, &scene);
            SPACE_RT.set(false);
            SPACE_COUNTERS.set(false);
            frame.expect("кадр")
        };
        let grid = render(false, true);
        let rt = render(true, true);
        assert_eq!(validation_error_count(), errors, "ошибки валидации Vulkan");
        let shadows = |f: &HeadlessImage| {
            f.space_stats
                .and_then(|s| s.rays)
                .map(|r| r[crate::counters::PASS_SHADOWS])
        };
        let (Some(a), Some(b)) = (shadows(&grid), shadows(&rt)) else {
            eprintln!("счётчиков лучей нет: видеокарта не умеет, сравнение только картинки");
            return;
        };
        for (name, c) in [("сетка", a), ("RT-ядра", b)] {
            let per = |x: u64| x as f64 / c.rays.max(1) as f64;
            eprintln!(
                "завод, тени 3D, {name}: лучей {}, шаг/луч {:.2}, сцена/луч {:.2}, \
                 объект/луч {:.2}, форма/луч {:.2}",
                c.rays,
                per(c.steps),
                per(c.scene),
                per(c.objects),
                per(c.forms)
            );
        }
        let (changed, worst, mean) = image_diff(&grid.image, &rt.image);
        let total = grid.image.rgba.len() / 4;
        eprintln!(
            "завод, RT-ядра против сетки: отличается {changed} точек из {total} \
             ({:.2} %), сильнее всего на {worst}, в среднем {mean:.3}",
            changed as f64 * 100.0 / total as f64
        );
        if b.forms == a.forms && b.steps == a.steps {
            eprintln!("видеокарта не умеет ray query: тени шли по сетке оба раза");
            assert_eq!(changed, 0);
            return;
        }
        // Полутень по каждому предмету отдельно ложится точками шагов не туда же, где у
        // сетки, поэтому совпадение не до бита: отличия — на ступень-другую в полутенях и
        // отдельные точки у краёв (на lavapipe 2026-11-23: 127 точек из 518 400, одна
        // точка у края — на 107). Лучи тени считают меньше форм; с коробками предметов в
        // шаге луча (М.1в) сетка отсекает почти так же: форм на луч 4,39 против 3,69.
        assert!(
            changed * 1000 < total,
            "RT-ядра меняют больше 0,1 % кадра: {changed} из {total}"
        );
        assert!(
            b.forms < a.forms,
            "форм на луч не меньше: {} против {}",
            b.forms,
            a.forms
        );
    }

    /// Кэш солнца (опыт Р2) на заводе и складе: карта неподвижного решает только то, что
    /// знает точно, у края тени и в полутени — живой луч по всем предметам. Без ошибок
    /// Vulkan; картинка почти та же, что без кэша (только шаги живого луча ложатся чуть
    /// иначе), а форм на луч тени меньше. Склад — сцена, где первая карта (с полутенью
    /// по карте) заметно размывала тени (Роман, 2026-11-24).
    #[test]
    #[ignore = "нужен драйвер Vulkan"]
    fn sun_cache_matches_live_shadows() {
        let options = GpuOptions {
            validation: true,
            gpu: None,
        };
        let errors = validation_error_count();
        let scenes = [
            (
                "завод",
                include_str!("../../../scenes/3d/factory.rspace"),
                (960, 540),
            ),
            (
                "склад",
                include_str!("../../../scenes/3d/warehouse.rspace"),
                (480, 270),
            ),
        ];
        for (name, text, (width, height)) in scenes {
            let scene = HeadlessScene {
                width,
                height,
                time: 1.0,
                shader_error: false,
                scene: DemoScene::Space,
                msaa: Msaa::X4,
                perceptual_edges: false,
                fill: crate::FillMode::default(),
                zoom: false,
                files: crate::UserFiles {
                    space: Some(text.into()),
                    space_dir: Some(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenes/3d").into()),
                    ..Default::default()
                },
            };
            let render = |cache: bool| {
                SUN_CACHE.set(cache);
                SPACE_COUNTERS.set(true);
                let frame = render_headless(&options, &scene);
                SUN_CACHE.set(false);
                SPACE_COUNTERS.set(false);
                frame.expect("кадр")
            };
            let live = render(false);
            let cached = render(true);
            assert_eq!(validation_error_count(), errors, "ошибки валидации Vulkan");
            let (changed, worst, mean) = image_diff(&live.image, &cached.image);
            let total = live.image.rgba.len() / 4;
            let strong = live
                .image
                .rgba
                .chunks(4)
                .zip(cached.image.rgba.chunks(4))
                .filter(|(a, b)| a.iter().zip(b.iter()).any(|(x, y)| x.abs_diff(*y) > 16))
                .count();
            eprintln!(
                "{name}, кэш солнца против живой тени: отличается {changed} точек из {total}, \
                 больше 16 — {strong}, сильнее всего на {worst}, в среднем {mean:.4}"
            );
            let shadows = |f: &HeadlessImage| {
                f.space_stats
                    .and_then(|s| s.rays)
                    .map(|r| r[crate::counters::PASS_SHADOWS])
            };
            let (Some(a), Some(b)) = (shadows(&live), shadows(&cached)) else {
                panic!("нет счётчиков лучей");
            };
            for (kind, c) in [("живая", a), ("кэш", b)] {
                let per = |x: u64| x as f64 / c.rays.max(1) as f64;
                eprintln!(
                    "{name}, тени 3D, {kind}: лучей {}, шаг/луч {:.2}, объект/луч {:.2}, \
                     форма/луч {:.2}",
                    c.rays,
                    per(c.steps),
                    per(c.objects),
                    per(c.forms)
                );
            }
            // На lavapipe 2026-11-24: завод — в среднем 0,01 из 255, больше 16 — около
            // десятка точек; форм на луч тени 8,58 → 6,32.
            assert!(
                mean < 0.05,
                "{name}: кэш солнца меняет кадр: в среднем {mean:.4}"
            );
            assert!(
                strong * 10_000 < total,
                "{name}: кэш солнца заметно меняет {strong} точек"
            );
            assert!(
                b.forms < a.forms,
                "{name}: форм на лучи тени не меньше: {} против {}",
                b.forms,
                a.forms
            );
        }
    }

    /// Тени из прошлого кадра (опыт Р3) на заводе: камера стоит, снимаемому кадру
    /// предшествует кадр на 1/20 секунды раньше. Пересчитывается только часть квадратов,
    /// а картинка та же, что у кадра, посчитанного целиком; без ошибок Vulkan.
    #[test]
    #[ignore = "нужен драйвер Vulkan"]
    fn factory_shadow_reuse_matches_full_frame() {
        let options = GpuOptions {
            validation: true,
            gpu: None,
        };
        let errors = validation_error_count();
        let scene = HeadlessScene {
            width: 960,
            height: 540,
            time: 1.0,
            shader_error: false,
            scene: DemoScene::Space,
            msaa: Msaa::X4,
            perceptual_edges: false,
            fill: crate::FillMode::default(),
            zoom: false,
            files: crate::UserFiles {
                space: Some(
                    include_str!("../../../scenes/3d/factory.rspace")
                        .replacen(
                            ",\n            circle: (radius: (6.0, 2.0), period: 20.0))",
                            ")",
                            1,
                        )
                        .into(),
                ),
                space_dir: Some(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenes/3d").into()),
                ..Default::default()
            },
        };
        let render = |reuse: bool| {
            SHADOW_REUSE.set(reuse);
            SPACE_COUNTERS.set(true);
            let frame = render_headless(&options, &scene);
            SHADOW_REUSE.set(false);
            SPACE_COUNTERS.set(false);
            frame.expect("кадр")
        };
        let full = render(false);
        let reused = render(true);
        assert_eq!(validation_error_count(), errors, "ошибки валидации Vulkan");
        let (changed, worst, mean) = image_diff(&full.image, &reused.image);
        let total = full.image.rgba.len() / 4;
        let tiles = reused.space_stats.and_then(|s| s.shadow_tiles);
        eprintln!(
            "завод, тени из прошлого кадра: квадратов пересчитано {tiles:?}; отличается \
             {changed} точек из {total}, сильнее всего на {worst}, в среднем {mean:.3}"
        );
        let shadows = |f: &HeadlessImage| {
            f.space_stats
                .and_then(|s| s.rays)
                .map(|r| r[crate::counters::PASS_SHADOWS].rays)
        };
        eprintln!(
            "лучей тени: целиком {:?}, из прошлого кадра {:?}",
            shadows(&full),
            shadows(&reused)
        );
        let (dirty, all) = tiles.expect("тени не взяты из прошлого кадра");
        assert!(dirty < all, "пересчитаны все квадраты");
        assert_eq!(changed, 0, "картинка отличается от посчитанной целиком");
    }

    /// Замер фильтра (опыт Р4): обычные и тензорные ядра размывают шум так же, как
    /// процессор (тензорные — с точностью половинных чисел); без ошибок Vulkan.
    #[test]
    #[ignore = "нужен драйвер Vulkan"]
    fn tensor_bench_matches_cpu_blur() {
        let options = GpuOptions {
            validation: true,
            gpu: None,
        };
        let errors = validation_error_count();
        let scene = HeadlessScene {
            width: 320,
            height: 180,
            time: 1.0,
            shader_error: false,
            scene: DemoScene::Space,
            msaa: Msaa::Off,
            perceptual_edges: false,
            fill: crate::FillMode::default(),
            zoom: false,
            files: crate::UserFiles::default(),
        };
        TENSOR_BENCH.set(true);
        BENCH_OUT.set(None);
        let frame = render_headless(&options, &scene);
        TENSOR_BENCH.set(false);
        let frame = frame.expect("кадр");
        assert_eq!(validation_error_count(), errors, "ошибки валидации Vulkan");
        let (plain, tensor, (w, h)) = BENCH_OUT.take().expect("замер не включился");
        let want = crate::tensor_bench::blur_cpu(&crate::tensor_bench::noise(w, h), w, h);
        let worst = |got: &[f32]| {
            assert_eq!(got.len(), want.len());
            got.iter()
                .zip(&want)
                .map(|(a, b)| (a - b).abs())
                .fold(0.0f32, f32::max)
        };
        let plain_err = worst(&plain);
        if let Some(t) = &frame.gpu_timings {
            eprintln!("замер фильтра {w}×{h}: {}", t.describe());
        }
        eprintln!("обычные ядра: расхождение с процессором до {plain_err}");
        assert!(plain_err < 1e-4, "обычные ядра считают не то");
        let Some(tensor) = tensor else {
            eprintln!("тензорных ядер нет: их ответ не проверен");
            return;
        };
        let tensor_err = worst(&tensor);
        eprintln!("тензорные ядра: расхождение с процессором до {tensor_err}");
        assert!(tensor_err < 1e-3, "тензорные ядра считают не то");
    }

    /// Кусочки моделей (Кл.1) и отсев закрытых (Кл.2): с ними кадр тот же до пикселя, что
    /// и без них (видеокарта выбросила только куски, которые не дали бы ни одного
    /// пикселя), а счётчики видимых кусков прочитаны с видеокарты. Сам выбор кусков сверен
    /// с перебором в тестах `clusters.rs` и `hiz.rs`.
    #[test]
    #[ignore = "нужен драйвер Vulkan"]
    fn gpu_model_clusters_keep_the_frame() {
        // Модели из файлов (станки, ящик), деревья фабрики (листва — треугольниками,
        // тысячи кусков: тут отсев виден) и листва со стеклом.
        let models = include_str!("../../../scenes/3d/models.rspace");
        for (file, tries) in [
            (models, 2),
            (include_str!("../../../scenes/3d/trees.rspace"), 1),
            // Стекло (Мк.3) среди листвы: непрозрачные части — кусочками, стекло —
            // своим проходом, кадр тот же, что без кусочков.
            (include_str!("../../../scenes/3d/foliage.rspace"), 1),
        ] {
            clusters_keep_the_frame(file, tries, false);
        }
        // Кл.2: стена между камерой и станками — их куски закрыты, отсев должен сработать.
        let wall = "    meshes: [\n        (name: \"стена\", material: \"синий\", \
                    at: (1.4, 1.2, 1.9), turn: (0.0, 36.0, 0.0), \
                    mesh: Block(size: (2.6, 2.4, 0.2))),\n";
        let walled = models.replacen("    meshes: [\n", wall, 1);
        assert_ne!(walled, models, "стена добавлена");
        clusters_keep_the_frame(&walled, 1, true);
    }

    /// Растяжение FSR 1: сцена «модели» в разрешении 3D 50 % с FSR 1 и с прежней кривой
    /// сравнивается с кадром в полном разрешении. FSR 1 даёт другой кадр, но не дальше от
    /// полного, чем прежний способ (с запасом), и без ошибок валидации.
    #[test]
    #[ignore = "нужен драйвер Vulkan"]
    fn gpu_fsr1_upscale_stays_close_to_full_resolution() {
        let options = GpuOptions {
            validation: true,
            gpu: None,
        };
        let errors = validation_error_count();
        let scene = HeadlessScene {
            width: 320,
            height: 240,
            time: 0.7,
            shader_error: false,
            scene: DemoScene::Space,
            msaa: Msaa::X4,
            perceptual_edges: false,
            fill: crate::FillMode::default(),
            zoom: false,
            files: crate::UserFiles {
                space: Some(include_str!("../../../scenes/3d/models.rspace").into()),
                space_dir: Some(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenes/3d").into()),
                ..Default::default()
            },
        };
        let full = render_headless(&options, &scene).expect("кадр");
        SPACE_SCALE.set(crate::SpaceScale::Half);
        let old = render_headless(&options, &scene).expect("кадр");
        SPACE_FSR1.set(true);
        SPACE_RCAS.set(false);
        let soft = render_headless(&options, &scene).expect("кадр");
        SPACE_RCAS.set(true);
        let fsr = render_headless(&options, &scene).expect("кадр");
        SPACE_FSR1.set(false);
        SPACE_SCALE.set(crate::SpaceScale::Full);
        let mean = |a: &[u8], b: &[u8]| {
            let sum: u64 = a
                .chunks_exact(4)
                .zip(b.chunks_exact(4))
                .map(|(x, y)| (0..3).map(|k| u64::from(x[k].abs_diff(y[k]))).sum::<u64>())
                .sum();
            sum as f64 / (a.len() / 4 * 3) as f64
        };
        let (to_old, to_fsr) = (
            mean(&full.image.rgba, &old.image.rgba),
            mean(&full.image.rgba, &fsr.image.rgba),
        );
        let between = mean(&old.image.rgba, &fsr.image.rgba);
        let to_soft = mean(&full.image.rgba, &soft.image.rgba);
        let rcas = mean(&soft.image.rgba, &fsr.image.rgba);
        eprintln!(
            "от полного: прежний {to_old:.2}, FSR 1 {to_fsr:.2} (без RCAS {to_soft:.2}); \
             между ними {between:.2}, RCAS меняет {rcas:.2}"
        );
        assert!(rcas > 0.0, "RCAS не включился");
        assert!(to_soft < to_old * 1.3 + 0.5, "EASU дальше от полного кадра");
        assert!(between > 0.0, "FSR 1 не включился");
        assert!(to_fsr < to_old * 1.3 + 0.5, "FSR 1 дальше от полного кадра");
        assert_eq!(validation_error_count(), errors, "ошибки валидации");
    }

    /// Кадр сцены `file` с кусочками и без (в режимах «как обычно» и, при `tries` 2,
    /// «треугольники»). `hidden` — кадр должен отбросить закрытые другими куски.
    fn clusters_keep_the_frame(file: &str, tries: usize, hidden: bool) {
        let options = GpuOptions {
            validation: true,
            gpu: None,
        };
        let errors = validation_error_count();
        let scene = HeadlessScene {
            width: 320,
            height: 240,
            time: 0.7,
            shader_error: false,
            scene: DemoScene::Space,
            msaa: Msaa::X4,
            perceptual_edges: false,
            fill: crate::FillMode::default(),
            zoom: false,
            files: crate::UserFiles {
                space: Some(file.into()),
                space_dir: Some(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenes/3d").into()),
                ..Default::default()
            },
        };
        for (triangles, occlusion) in [(false, false), (false, true), (true, true)]
            .into_iter()
            .filter(|&(t, _)| !t || tries > 1)
        {
            TRIANGLES.set(triangles);
            MODEL_OCCLUSION.set(occlusion);
            // Два кадра: первому пирамиды прошлого кадра нет, второй отсеивает по ней.
            FRAMES.set(2);
            let with = render_headless(&options, &scene).expect("кадр");
            MODEL_CLUSTERS.set(false);
            let without = render_headless(&options, &scene).expect("кадр");
            FRAMES.set(0);
            MODEL_CLUSTERS.set(true);
            MODEL_OCCLUSION.set(true);
            TRIANGLES.set(false);
            let differ = with
                .image
                .rgba
                .chunks_exact(4)
                .zip(without.image.rgba.chunks_exact(4))
                .filter(|(x, y)| x != y)
                .count();
            let clusters = with
                .space_stats
                .and_then(|s| s.model_clusters)
                .expect("кадр шёл с кусочками");
            eprintln!(
                "«треугольники» {triangles}, отсев закрытых {occlusion}: {clusters:?}, \
                 пикселей отличается {differ}"
            );
            assert_eq!(clusters.occlusion, occlusion);
            if hidden && occlusion {
                assert!(clusters.hidden > 0, "закрытые стеной куски нарисованы");
            }
            assert!(clusters.seen > 0 && clusters.seen + clusters.hidden <= clusters.checked);
            assert!(clusters.checked > 0 && clusters.total > 0);
            assert!(
                without.space_stats.and_then(|s| s.model_clusters).is_none(),
                "без кусочков счётчиков нет"
            );
            assert_eq!(differ, 0, "кадр с кусочками другой");
        }
        assert_eq!(validation_error_count(), errors, "ошибки валидации");
    }

    /// Модели из файлов на видеокарте (С.9е) рисуются так же, как собранные в кадре:
    /// сцена моделей (текстура ящика, нормали станков, вращение малого станка) и она же в
    /// режиме «треугольники» (модели и в картах теней солнца и ламп) — оба способа дают
    /// почти один кадр.
    #[test]
    #[ignore = "нужен драйвер Vulkan"]
    fn gpu_models_match_per_frame_models() {
        let options = GpuOptions {
            validation: true,
            gpu: None,
        };
        let errors = validation_error_count();
        let file = include_str!("../../../scenes/3d/models.rspace");
        let scene = HeadlessScene {
            width: 320,
            height: 240,
            time: 0.7,
            shader_error: false,
            scene: DemoScene::Space,
            msaa: Msaa::X4,
            perceptual_edges: false,
            fill: crate::FillMode::default(),
            zoom: false,
            files: crate::UserFiles {
                space: Some(file.into()),
                space_dir: Some(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenes/3d").into()),
                ..Default::default()
            },
        };
        // Без моделей — чтобы знать, что модели в кадре вообще есть.
        let cut = file.find("    meshes: [").expect("модели в файле");
        let rest = &file[cut..];
        let close = rest.find("\n    ],\n").expect("конец моделей") + "\n    ],\n".len();
        let bare = format!("{}{}", &file[..cut], &rest[close..]);
        let none = render_headless(
            &options,
            &HeadlessScene {
                files: crate::UserFiles {
                    space: Some(bare.into()),
                    ..scene.files.clone()
                },
                ..scene.clone()
            },
        )
        .expect("кадр");
        for triangles in [false, true] {
            TRIANGLES.set(triangles);
            let gpu = render_headless(&options, &scene);
            MODELS_PER_FRAME.set(true);
            let cpu = render_headless(&options, &scene);
            MODELS_PER_FRAME.set(false);
            TRIANGLES.set(false);
            let (gpu, cpu) = (gpu.expect("кадр"), cpu.expect("кадр"));
            let differ = gpu
                .image
                .rgba
                .chunks_exact(4)
                .zip(cpu.image.rgba.chunks_exact(4))
                .filter(|(x, y)| x[..3].iter().zip(&y[..3]).any(|(p, q)| p.abs_diff(*q) > 8))
                .count();
            let models = gpu
                .image
                .rgba
                .chunks_exact(4)
                .zip(none.image.rgba.chunks_exact(4))
                .filter(|(x, y)| x[..3].iter().zip(&y[..3]).any(|(p, q)| p.abs_diff(*q) > 8))
                .count();
            eprintln!(
                "«треугольники» {triangles}: пикселей отличается {differ}, моделей в кадре {models}"
            );
            assert!(models > 5000, "модели в кадре: {models}");
            assert!(differ < 40, "«треугольники» {triangles}: {differ} пикселей");
        }
        assert_eq!(validation_error_count(), errors, "ошибки валидации");
    }

    /// Мк.1: у куста из скрещённых листов сквозь дыры видно то, что за ним, у стенки —
    /// рельеф по карте нормалей. Мк.2: у стали блеск по картинке шероховатости и металла, у
    /// табло свечение по картинке. Сцена рисуется с моделью как есть, без выреза и без карты
    /// нормалей (те же файлы, у которых в тексте glTF вырез или карта затёрты пробелами):
    /// кадры должны заметно отличаться, а ошибок валидации — не быть. В режиме
    /// «треугольники» листья ещё и бросают тень по карте теней с вырезом.
    #[test]
    #[ignore = "нужен драйвер Vulkan"]
    fn gpu_model_cutout_and_normal_maps() {
        let options = GpuOptions {
            validation: true,
            gpu: None,
        };
        let errors = validation_error_count();
        let scenes = concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenes/3d");
        let file = include_str!("../../../scenes/3d/foliage.rspace");
        let glb = std::fs::read(format!("{scenes}/models/foliage.glb")).expect("foliage.glb");
        // Копия модели, где кусок текста glTF затёрт пробелами (длина та же).
        let without = |what: &str| -> String {
            let at = glb
                .windows(what.len())
                .position(|w| w == what.as_bytes())
                .unwrap_or_else(|| panic!("в foliage.glb нет «{what}»"));
            let mut bytes = glb.clone();
            bytes[at..at + what.len()].fill(b' ');
            let dir = std::env::temp_dir().join(format!(
                "reyvec-mk1-{}-{}",
                std::process::id(),
                what.len()
            ));
            std::fs::create_dir_all(dir.join("models")).expect("папка");
            std::fs::write(dir.join("models/foliage.glb"), bytes).expect("модель");
            dir.to_string_lossy().into_owned()
        };
        let shot = |dir: String| {
            let scene = HeadlessScene {
                width: 320,
                height: 240,
                time: 0.0,
                shader_error: false,
                scene: DemoScene::Space,
                msaa: Msaa::X4,
                perceptual_edges: false,
                fill: crate::FillMode::default(),
                zoom: false,
                files: crate::UserFiles {
                    space: Some(file.into()),
                    space_dir: Some(dir.into()),
                    ..Default::default()
                },
            };
            render_headless(&options, &scene).expect("кадр").image
        };
        let differ = |a: &FrameImage, b: &FrameImage| {
            a.rgba
                .chunks_exact(4)
                .zip(b.rgba.chunks_exact(4))
                .filter(|(x, y)| x[..3].iter().zip(&y[..3]).any(|(p, q)| p.abs_diff(*q) > 8))
                .count()
        };
        let dump = |name: &str, img: &FrameImage| {
            if let Ok(dir) = std::env::var("REYVEC_DUMP_DIR") {
                std::fs::write(format!("{dir}/{name}.rgba"), &img.rgba).expect("снимок");
            }
        };
        let no_cut = without("\"alphaMode\": \"MASK\", \"alphaCutoff\": 0.5, ");
        let no_relief = without("\"normalTexture\": {\"index\": 2}, ");
        let no_mr = without(", \"metallicRoughnessTexture\": {\"index\": 3}");
        let no_emit_map = without("\"emissiveTexture\": {\"index\": 4}, ");
        for triangles in [false, true] {
            TRIANGLES.set(triangles);
            let full = shot(scenes.into());
            let solid = shot(no_cut.clone());
            let flat = shot(no_relief.clone());
            TRIANGLES.set(false);
            dump(&format!("full-{triangles}"), &full);
            dump(&format!("solid-{triangles}"), &solid);
            dump(&format!("flat-{triangles}"), &flat);
            let (holes, relief) = (differ(&full, &solid), differ(&full, &flat));
            eprintln!("«треугольники» {triangles}: дыры в листьях {holes}, рельеф {relief}");
            assert!(holes > 1500, "«треугольники» {triangles}: дыры {holes}");
            assert!(relief > 300, "«треугольники» {triangles}: рельеф {relief}");
            if triangles {
                continue;
            }
            // Мк.2: без картинки шероховатости сталь вся матовая (числа 1 и 1), без картинки
            // свечения табло светится целиком.
            let (matte, glowing) = (shot(no_mr.clone()), shot(no_emit_map.clone()));
            dump("matte", &matte);
            dump("glowing", &glowing);
            let (mr, emit) = (differ(&full, &matte), differ(&full, &glowing));
            eprintln!("шероховатость по картинке {mr}, свечение по картинке {emit}");
            assert!(mr > 200, "шероховатость по картинке: {mr}");
            assert!(emit > 300, "свечение по картинке: {emit}");
        }
        assert_eq!(validation_error_count(), errors, "ошибки валидации");
    }

    /// Стекло (Мк.3): сцена листьев со стеклом и без него. Сквозь зелёное стекло кадр
    /// зеленеет, сквозь красную плёнку — краснеет; ошибок валидации нет.
    #[test]
    #[ignore = "нужен драйвер Vulkan"]
    fn gpu_model_glass() {
        let options = GpuOptions {
            validation: true,
            gpu: None,
        };
        let errors = validation_error_count();
        let scenes = concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenes/3d");
        let with = include_str!("../../../scenes/3d/foliage.rspace");
        let glass_line = "        (name: \"стекло\", at: (0.0, 0.0, 0.0), mesh: Model(file: \"models/glass.glb\")),\n";
        assert!(with.contains(glass_line), "в foliage.rspace нет стекла");
        let without = with.replace(glass_line, "");
        let shot = |file: &str| {
            let scene = HeadlessScene {
                width: 320,
                height: 240,
                time: 0.0,
                shader_error: false,
                scene: DemoScene::Space,
                msaa: Msaa::X4,
                perceptual_edges: false,
                fill: crate::FillMode::default(),
                zoom: false,
                files: crate::UserFiles {
                    space: Some(file.into()),
                    space_dir: Some(scenes.into()),
                    ..Default::default()
                },
            };
            render_headless(&options, &scene).expect("кадр").image
        };
        for triangles in [false, true] {
            TRIANGLES.set(triangles);
            let (glass, clear) = (shot(with), shot(&without));
            TRIANGLES.set(false);
            if let Ok(dir) = std::env::var("REYVEC_DUMP_DIR") {
                std::fs::write(format!("{dir}/glass-{triangles}.rgba"), &glass.rgba)
                    .expect("снимок");
                std::fs::write(format!("{dir}/clear-{triangles}.rgba"), &clear.rgba)
                    .expect("снимок");
            }
            // Доля зелёного и красного в точке: (r, g) / (r + g + b).
            let share = |p: &[u8]| {
                let sum = f32::from(p[0]) + f32::from(p[1]) + f32::from(p[2]) + 1.0;
                (f32::from(p[0]) / sum, f32::from(p[1]) / sum)
            };
            let (mut greener, mut redder) = (0, 0);
            for (a, b) in glass.rgba.chunks_exact(4).zip(clear.rgba.chunks_exact(4)) {
                let ((ra, ga), (rb, gb)) = (share(a), share(b));
                if ga > gb + 0.05 && ra < rb {
                    greener += 1;
                }
                if ra > rb + 0.05 && ga < gb {
                    redder += 1;
                }
            }
            eprintln!("«треугольники» {triangles}: зеленее {greener}, краснее {redder}");
            assert!(
                greener > 1000,
                "«треугольники» {triangles}: зелёное стекло {greener}"
            );
            assert!(
                redder > 500,
                "«треугольники» {triangles}: красная плёнка {redder}"
            );
        }
        assert_eq!(validation_error_count(), errors, "ошибки валидации");
    }

    /// Тени моделей от кирпичей поля (8.15) — почти те же, что от прежних заменителей из
    /// плоскостей граней: сцена моделей рисуется с кирпичами, с плоскостями и совсем без
    /// теней моделей. Кирпичи от плоскостей отличаются намного меньше, чем «без теней»
    /// от плоскостей: кирпич бросает ту же тень, а не пропал.
    #[test]
    #[ignore = "нужен драйвер Vulkan"]
    fn brick_shadows_match_plane_shadows() {
        let options = GpuOptions {
            validation: true,
            gpu: None,
        };
        let errors = validation_error_count();
        let file = include_str!("../../../scenes/3d/models.rspace");
        let scene = |text: String| HeadlessScene {
            width: 320,
            height: 240,
            time: 0.0,
            shader_error: false,
            scene: DemoScene::Space,
            msaa: Msaa::X4,
            perceptual_edges: false,
            fill: crate::FillMode::default(),
            zoom: false,
            files: crate::UserFiles {
                space: Some(text.into()),
                space_dir: Some(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenes/3d").into()),
                ..Default::default()
            },
        };
        let bricks = render_headless(&options, &scene(file.to_owned())).expect("кадр");
        PLANE_SHADOWS.set(true);
        let planes = render_headless(&options, &scene(file.to_owned()));
        PLANE_SHADOWS.set(false);
        let planes = planes.expect("кадр");
        let none = render_headless(
            &options,
            &scene(file.replace("mesh: ", "shadow: false, mesh: ")),
        )
        .expect("кадр");
        let differ = |a: &[u8], b: &[u8]| {
            a.chunks_exact(4)
                .zip(b.chunks_exact(4))
                .filter(|(x, y)| x[..3].iter().zip(&y[..3]).any(|(p, q)| p.abs_diff(*q) > 16))
                .count()
        };
        let brick_vs_planes = differ(&bricks.image.rgba, &planes.image.rgba);
        let none_vs_planes = differ(&none.image.rgba, &planes.image.rgba);
        eprintln!(
            "пикселей отличается: кирпичи от плоскостей {brick_vs_planes}, без теней от \
             плоскостей {none_vs_planes}"
        );
        // С 8.20к нормаль модели, видной вскользь, не переворачивается к камере: на их
        // тени ложится на пару пикселей меньше (1498 на lavapipe), поэтому порог 1400.
        assert!(
            none_vs_planes > 1400,
            "тени моделей в кадре: {none_vs_planes}"
        );
        assert!(
            brick_vs_planes * 3 < none_vs_planes,
            "кирпичи бросают ту же тень: {brick_vs_planes} из {none_vs_planes}"
        );
        assert_eq!(validation_error_count(), errors, "ошибки валидации");
    }

    /// Тени моделей картами (Тр.1): сцена только из моделей файлов и пола рисуется с
    /// тенями лучами по кирпичам, картами по треугольникам и совсем без теней моделей.
    /// Карты бросают ту же тень (отличие от лучей намного меньше, чем «без теней»), и
    /// карты в кадре правда есть.
    #[test]
    #[ignore = "нужен драйвер Vulkan"]
    fn model_shadow_maps_match_ray_shadows() {
        let options = GpuOptions {
            validation: true,
            gpu: None,
        };
        let errors = validation_error_count();
        // Без шара SDF: формы в картах не видны, и с ними карты не включаются.
        let file: String = include_str!("../../../scenes/3d/models.rspace")
            .lines()
            .filter(|l| !l.contains("shape: Sphere"))
            .collect::<Vec<_>>()
            .join("\n");
        let scene = |text: String| HeadlessScene {
            width: 320,
            height: 240,
            time: 0.0,
            shader_error: false,
            scene: DemoScene::Space,
            msaa: Msaa::X4,
            perceptual_edges: false,
            fill: crate::FillMode::default(),
            zoom: false,
            files: crate::UserFiles {
                space: Some(text.into()),
                space_dir: Some(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenes/3d").into()),
                ..Default::default()
            },
        };
        let rays = render_headless(&options, &scene(file.clone())).expect("кадр");
        MODEL_SHADOW_MAPS.set(true);
        let maps = render_headless(&options, &scene(file.clone()));
        MODEL_SHADOW_MAPS.set(false);
        let maps = maps.expect("кадр");
        let none = render_headless(
            &options,
            &scene(file.replace("mesh: ", "shadow: false, mesh: ")),
        )
        .expect("кадр");
        // Проходы видны, если видеокарта умеет замерять время (lavapipe умеет).
        let passes = |f: &HeadlessImage| {
            f.gpu_timings
                .as_ref()
                .map(|t| t.passes.iter().any(|p| p.name == "карты теней ламп"))
        };
        assert_ne!(passes(&rays), Some(true), "без флага карт нет");
        assert_ne!(passes(&maps), Some(false), "с флагом карты рисуются");
        let differ = |a: &[u8], b: &[u8]| {
            a.chunks_exact(4)
                .zip(b.chunks_exact(4))
                .filter(|(x, y)| x[..3].iter().zip(&y[..3]).any(|(p, q)| p.abs_diff(*q) > 16))
                .count()
        };
        let maps_vs_rays = differ(&maps.image.rgba, &rays.image.rgba);
        let none_vs_rays = differ(&none.image.rgba, &rays.image.rgba);
        eprintln!(
            "пикселей отличается: карты от лучей {maps_vs_rays}, без теней от лучей \
             {none_vs_rays}"
        );
        assert!(none_vs_rays > 1000, "тени моделей в кадре: {none_vs_rays}");
        assert!(
            maps_vs_rays * 3 < none_vs_rays,
            "карты бросают ту же тень: {maps_vs_rays} из {none_vs_rays}"
        );
        assert_eq!(validation_error_count(), errors, "ошибки валидации");
    }

    /// Ни один проход не читает то, что в этом кадре никто не записал (8.0). Кадр
    /// рисуется дважды: временные картинки перед ним залиты разным мусором (не-числом и
    /// обычным числом). Если проход читает незаполненную память, мусор попадает в кадр, и
    /// кадры расходятся. Так нашлось чтение по краю света в 2D-комнате: на ПК Романа оно
    /// не видно, но на другом драйвере может дать цветные точки.
    #[test]
    #[ignore = "нужен драйвер Vulkan"]
    fn no_pass_reads_unwritten_memory() {
        use crate::graph::Poison;
        let options = GpuOptions {
            validation: true,
            gpu: None,
        };
        let base = HeadlessScene {
            width: 640,
            height: 360,
            time: 1.0,
            shader_error: false,
            scene: DemoScene::File,
            msaa: Msaa::X4,
            perceptual_edges: false,
            fill: crate::FillMode::Triangles,
            zoom: false,
            files: crate::UserFiles::default(),
        };
        let room = HeadlessPlay {
            start: Some([-0.6, -0.5]),
            ..Default::default()
        };
        let level = |render| HeadlessPlay {
            level: Some(render),
            ..room.clone()
        };
        let cases: Vec<(&str, HeadlessScene, Option<HeadlessPlay>)> = vec![
            ("2D-комната", base.clone(), Some(room.clone())),
            (
                "лаборатория",
                HeadlessScene {
                    scene: DemoScene::Lab,
                    ..base.clone()
                },
                None,
            ),
            (
                "лампы",
                HeadlessScene {
                    scene: DemoScene::Lamps,
                    ..base.clone()
                },
                None,
            ),
            (
                "слизь и магия",
                HeadlessScene {
                    scene: DemoScene::Blobs,
                    ..base.clone()
                },
                None,
            ),
            ("3D", hollow_side(), None),
            (
                "2.5D, поле",
                base.clone(),
                Some(level(crate::LevelRender::Field)),
            ),
            (
                "2.5D, треугольники",
                base.clone(),
                Some(level(crate::LevelRender::Triangles)),
            ),
        ];
        // Имена временных картинок, по которым ищется виновная, если кадры разошлись.
        const NAMES: [&str; 19] = [
            "кадр сцены",
            "маска теней",
            "семена поля",
            "поле расстояний",
            "свет",
            "каскад света",
            "свечение вниз",
            "свечение вверх",
            "слой",
            "слой MSAA",
            "конусы 3D",
            "буфер геометрии 3D",
            "тени 3D",
            "края 3D",
            "цвет 3D",
            "полигоны 3D",
            "глубина полигонов 3D",
            "карты теней ламп",
            "глубина карт теней",
        ];
        // Сколько пикселей отличается, их границы и первый отличающийся пиксель.
        let compare = |scene: &HeadlessScene, play: Option<&HeadlessPlay>, only| {
            let mut frames = Vec::new();
            for poison in [Poison::Nan, Poison::Number] {
                POISON.set(Some(poison));
                POISON_ONLY.set(only);
                let frame = render_headless_play(&options, scene, play);
                POISON.set(None);
                POISON_ONLY.set(None);
                frames.push(frame.expect("кадр").image);
            }
            let (a, b) = (&frames[0], &frames[1]);
            let (mut count, mut lo, mut hi, mut first) = (0usize, [u32::MAX; 2], [0u32; 2], None);
            for y in 0..a.height {
                for x in 0..a.width {
                    if a.pixel(x, y) != b.pixel(x, y) {
                        count += 1;
                        lo = [lo[0].min(x), lo[1].min(y)];
                        hi = [hi[0].max(x), hi[1].max(y)];
                        first = first.or(Some(([x, y], a.pixel(x, y), b.pixel(x, y))));
                    }
                }
            }
            (count, lo, hi, first)
        };
        let errors = validation_error_count();
        let mut failed = Vec::new();
        for (name, scene, play) in &cases {
            let (count, lo, hi, first) = compare(scene, play.as_ref(), None);
            eprintln!("{name}: отличаются {count} пикселей");
            if count == 0 {
                continue;
            }
            eprintln!(
                "  область x {}..={}, y {}..={}; первый {first:?}",
                lo[0], hi[0], lo[1], hi[1]
            );
            for image in NAMES {
                let (count, lo, hi, _) = compare(scene, play.as_ref(), Some(image));
                if count > 0 {
                    eprintln!(
                        "  мусор в «{image}»: {count} пикселей, x {}..={}, y {}..={}",
                        lo[0], hi[0], lo[1], hi[1]
                    );
                }
            }
            failed.push(*name);
        }
        assert_eq!(validation_error_count(), errors, "ошибки валидации");
        assert!(failed.is_empty(), "читают незаполненную память: {failed:?}");
    }

    /// Сцена «3D» для опыта 7.18б: пол, две лампы и две выдавленные фигуры верхнего
    /// уровня, как сердце и облако в scenes/3d/vector.rspace (со скруглением рёбер и без).
    fn extruded_scene() -> HeadlessScene {
        const SPACE: &str = r#"(
    format: "reyvec-space",
    version: 1,
    camera: Some((eye: (0.4, 2.3, 6.0), look_at: (0.0, 0.8, 0.0))),
    materials: [
        (name: "пол", color: (0.18, 0.19, 0.21), grid: true),
        (name: "красный", color: (0.85, 0.15, 0.20)),
        (name: "облако", color: (0.85, 0.88, 0.95)),
    ],
    lamps: [
        (at: (-1.0, 2.4, 2.0), color: (1.0, 0.65, 0.35), power: 7.0, range: 7.0, bulb: 0.08),
        (at: (2.4, 2.2, 0.5), color: (0.40, 0.65, 1.0), power: 5.0, range: 6.0, bulb: 0.08),
    ],
    objects: [
        (name: "пол", material: "пол", shape: Plane(normal: (0.0, 1.0, 0.0), offset: 0.0)),
        (name: "сердце", material: "красный", at: (-0.6, 1.2, 0.8), turn: (0.0, -15.0, 0.0),
            shape: Extrude(
                profile: "M 0 -0.6 C -0.2 -0.4 -0.7 -0.1 -0.7 0.25 C -0.7 0.55 -0.45 0.7 -0.25 0.7 C -0.1 0.7 0 0.6 0 0.5 C 0 0.6 0.1 0.7 0.25 0.7 C 0.45 0.7 0.7 0.55 0.7 0.25 C 0.7 -0.1 0.2 -0.4 0 -0.6 Z",
                depth: 0.35, round: 0.1)),
        (name: "облако", material: "облако", at: (0.0, 2.4, -3.0),
            shape: Extrude(
                profile: "M -1.0 0 A 0.35 0.35 0 0 0 -0.5 0.3 A 0.45 0.45 0 0 0 0.3 0.45 A 0.4 0.4 0 0 0 0.9 0.2 A 0.25 0.25 0 0 0 1.0 0 Z",
                depth: 0.03)),
    ],
)"#;
        HeadlessScene {
            width: 640,
            height: 360,
            time: 1.0,
            shader_error: false,
            scene: DemoScene::Space,
            msaa: Msaa::Off,
            perceptual_edges: false,
            fill: crate::FillMode::default(),
            zoom: false,
            files: crate::UserFiles {
                space: Some(SPACE.into()),
                ..Default::default()
            },
        }
    }

    /// Выдавленная фигура через поле слоя (7.18б) и через слова программы — одна
    /// картинка: условие 0020 — изменившихся точек не больше 0,5 %, худшая не больше
    /// 16/255. Поле 7.10 при этом выключено: сравнивается сам примитив. Поле без
    /// прямоугольника фигуры — бесконечный путь поля уровня 7.18в: без шара-границы, в
    /// списке бесконечных объектов, за сеткой только правило края. За маленькой сеткой
    /// профиля оно занижает расстояние, полутени рядом чуть темнее (на lavapipe
    /// 558 точек, худшая 15/255), поэтому худшая точка у него — до 48/255, как у поля 7.10;
    /// у поля уровня сетка накрывает весь уровень. Последний кадр — с
    /// полем 7.10, которое печёт кубики и по примитиву «поле слоя» (field_bake.slang
    /// читает картинку): картинка с полем отличается от кадра без поля так же мало, как у
    /// обычных форм.
    #[test]
    #[ignore = "нужен драйвер Vulkan"]
    fn extrude_through_a_layer_field_draws_the_same_picture() {
        let options = GpuOptions {
            validation: true,
            gpu: None,
        };
        let errors = validation_error_count();
        FIELD_OFF.set(true);
        let plain = render_headless(&options, &extruded_scene());
        EXTRUDE_FIELD.set(true);
        let field = render_headless(&options, &extruded_scene());
        FIELD_NO_RECT.set(true);
        let unbounded = render_headless(&options, &extruded_scene());
        FIELD_NO_RECT.set(false);
        FIELD_OFF.set(false);
        let baked = render_headless(&options, &extruded_scene());
        EXTRUDE_FIELD.set(false);
        let plain = plain.expect("кадр выдавливанием");
        let field = field.expect("кадр через поле слоя");
        let unbounded = unbounded.expect("кадр через поле слоя без прямоугольника");
        let baked = baked.expect("кадр через поле слоя с полем 7.10");
        assert_eq!(validation_error_count(), errors, "ошибки проверки Vulkan");
        assert_eq!(plain.field_shapes, 0);
        assert_eq!(field.field_shapes, 2, "сердце и облако через поле слоя");
        assert_eq!(unbounded.field_shapes, 2);
        assert_eq!(baked.field_shapes, 2);
        assert!(baked.field.is_some(), "поле 7.10 считалось");
        let total = plain.image.rgba.len() / 4;
        for (what, other, limit) in [("", &field, 16), (" без прямоугольника", &unbounded, 47)]
        {
            let (changed, worst, mean) = image_diff(&plain.image, &other.image);
            eprintln!(
                "поле слоя{what} против выдавливания: {changed} пикселей, наибольшая {worst}, \
                 средняя {mean:.3}"
            );
            assert!(
                changed * 200 <= total,
                "поле слоя{what}: отличаются {changed} пикселей из {total}"
            );
            assert!(
                worst <= limit,
                "поле слоя{what}: наибольшая разница канала {worst}"
            );
        }
        if let Ok(dir) = std::env::var("PPM_DIR") {
            for (kind, f) in [
                ("extrude", &plain),
                ("layer-field", &field),
                ("unbounded", &unbounded),
                ("baked", &baked),
            ] {
                let mut out = format!("P6 {} {} 255\n", f.image.width, f.image.height).into_bytes();
                for px in f.image.rgba.chunks(4) {
                    out.extend_from_slice(&px[..3]);
                }
                std::fs::write(format!("{dir}/extrude-{kind}.ppm"), out).expect("ppm");
            }
        }
        let (changed, worst, mean) = image_diff(&field.image, &baked.image);
        eprintln!(
            "поле слоя с полем 7.10 и без: {changed} пикселей, наибольшая {worst}, средняя {mean:.3}"
        );
        assert!(
            changed * 200 < total,
            "с полем 7.10 отличаются {changed} пикселей из {total}"
        );
        assert!(worst < 48, "с полем 7.10 наибольшая разница канала {worst}");
    }

    /// Вид на полую коробку сбоку (как эталон space-hollow-side-2s).
    fn hollow_side() -> HeadlessScene {
        let space = include_str!("../../../scenes/3d/space.rspace").replacen(
            "version: 1,",
            "version: 1,\n    camera: Some((eye: (4.9, 0.9, 3.3), look_at: (3.4, 0.6, 2.6))),",
            1,
        );
        HeadlessScene {
            width: 640,
            height: 360,
            time: 2.0,
            shader_error: false,
            scene: DemoScene::Space,
            msaa: Msaa::Off,
            perceptual_edges: false,
            fill: crate::FillMode::default(),
            zoom: false,
            files: crate::UserFiles {
                space: Some(space.into()),
                ..Default::default()
            },
        }
    }

    /// Перенос куба в редакторе уровня 3D (жалоба Романа 2026-12-28): кадр после правки
    /// файла (и после смены сцены) тот же, что у свежего окна с новым файлом: от прошлой
    /// сцены на видеокарте ничего не остаётся.
    #[test]
    #[ignore = "нужен драйвер Vulkan"]
    fn edited_level_frame_matches_fresh() {
        let options = GpuOptions {
            validation: true,
            gpu: None,
        };
        let scene = cube_level(cube_level_text(1.2, 0.08));
        let errors = validation_error_count();
        let fresh = render_headless(&options, &scene).expect("кадр с новым файлом");
        let before: [&'static str; 2] = [
            cube_level_text(-1.2, 0.08).leak(),
            include_str!("../../../scenes/3d/space.rspace"),
        ];
        for (k, text) in before.into_iter().enumerate() {
            SPACE_BEFORE.set(Some(text));
            let edited = render_headless(&options, &scene);
            SPACE_BEFORE.set(None);
            let edited = edited.expect("кадр после правки");
            let (changed, worst, _) = image_diff(&fresh.image, &edited.image);
            assert_eq!(
                changed, 0,
                "правка {k}: отличаются {changed} пикселей (до {worst})"
            );
        }
        assert_eq!(validation_error_count(), errors, "ошибки валидации");
    }

    /// Шарик лампы не роняет тень от неба (найдено при разборе той же жалобы): пол вокруг
    /// начала координат с шариком и без него одинаковый. Раньше там лежало тёмное пятно,
    /// похожее на тень куба, который оттуда унесли.
    #[test]
    #[ignore = "нужен драйвер Vulkan"]
    fn lamp_bulb_casts_no_shadow() {
        let options = GpuOptions {
            validation: true,
            gpu: None,
        };
        let errors = validation_error_count();
        let with =
            render_headless(&options, &cube_level(cube_level_text(1.2, 0.08))).expect("кадр");
        let without =
            render_headless(&options, &cube_level(cube_level_text(1.2, 0.0))).expect("кадр");
        // Пол у начала координат (там пятно и было), далеко от шарика и его ореола.
        let mut worst = 0u8;
        for y in 95..125 {
            for x in 115..165 {
                let (a, b) = (with.image.pixel(x, y), without.image.pixel(x, y));
                for c in 0..3 {
                    worst = worst.max(a[c].abs_diff(b[c]));
                }
            }
        }
        assert!(worst <= 2, "шарик лампы затеняет пол: разница {worst}");
        assert_eq!(validation_error_count(), errors, "ошибки валидации");
    }

    /// Уровень, как «новая сцена 3D» редактора: пол, куб в `x`, лампа с шариком `bulb`.
    fn cube_level_text(x: f32, bulb: f32) -> String {
        format!(
            "(format: \"reyvec-space\", version: 1,
              camera: Some((eye: (3.0, 2.2, 4.0), look_at: (0.0, 0.5, 0.0))),
              materials: [
                (name: \"пол\", color: (0.18, 0.19, 0.21), grid: true),
                (name: \"глина\", color: (0.75, 0.55, 0.42)),
              ],
              lamps: [(at: (1.5, 2.5, 2.0), color: (1.0, 0.9, 0.75), power: 6.0, range: 8.0, bulb: {bulb})],
              objects: [
                (name: \"пол\", material: \"пол\", at: (0.0, -0.05, 0.0), shape: Box(size: (8.0, 0.1, 8.0))),
                (name: \"куб\", material: \"глина\", at: ({x}, 0.4, 0.0), shape: Box(size: (0.8, 0.8, 0.8))),
              ])"
        )
    }

    fn cube_level(text: String) -> HeadlessScene {
        HeadlessScene {
            width: 320,
            height: 180,
            time: 1.0,
            shader_error: false,
            scene: DemoScene::Space,
            msaa: Msaa::Off,
            perceptual_edges: false,
            fill: crate::FillMode::default(),
            zoom: false,
            files: crate::UserFiles {
                space: Some(text.into()),
                ..Default::default()
            },
        }
    }

    /// Вид на полую коробку спереди сверху: её низ касается пола наклонной линией (камера
    /// со снимка Романа, 7.11).
    fn hollow_contact(width: u32, height: u32) -> HeadlessScene {
        let space = include_str!("../../../scenes/3d/space.rspace").replacen(
            "version: 1,",
            "version: 1,\n    camera: Some((eye: (4.4, 1.1, 4.7), look_at: (3.4, 0.4, 2.6))),",
            1,
        );
        let mut scene = hollow_side();
        scene.width = width;
        scene.height = height;
        scene.files.space = Some(space.into());
        scene
    }

    /// Отдельных тёмных точек: пиксель темнее соседей сверху и снизу (через один — на 60
    /// ступеней, рядом — на 20).
    fn dark_dots(image: &FrameImage) -> usize {
        let (w, h) = (image.width as usize, image.height as usize);
        let light = |x: usize, y: usize| {
            let i = (y * w + x) * 4;
            i32::from(*image.rgba[i..i + 3].iter().max().unwrap_or(&0))
        };
        let mut dots = 0;
        for y in 2..h - 2 {
            for x in 0..w {
                let l = light(x, y);
                if light(x, y - 2) > l + 60
                    && light(x, y + 2) > l + 60
                    && light(x, y - 1) > l + 20
                    && light(x, y + 1) > l + 20
                {
                    dots += 1;
                }
            }
        }
        dots
    }

    /// Под коробкой у пола нет ряда чёрных точек (7.11). Пол под скруглённым низом
    /// поднимался для луча тени внутрь скругления и считался освещённым, а соседний —
    /// тёмным; на наклонной линии касания выходили «зубцы». Было 586 точек на весь кадр
    /// 1920×1080, стало 46 (тонкие линии сетки и края дыр).
    #[test]
    #[ignore = "нужен драйвер Vulkan"]
    fn no_dark_dots_under_boxes() {
        let options = GpuOptions {
            validation: true,
            gpu: None,
        };
        let frame = render_headless(&options, &hollow_contact(1920, 1080)).expect("кадр");
        let dots = dark_dots(&frame.image);
        eprintln!("тёмных точек: {dots}");
        assert!(dots < 150, "тёмных точек {dots}");
    }

    /// Под большой коробкой нет чёрного клина (7.13, снимок Романа: камера у пола между
    /// коробками). Пол под скруглённым низом не освещён солнцем, а прежнее затенение в
    /// углах давало ему 1 % неба: на этом виде было 2556 чёрных пикселей из 960×504.
    #[test]
    #[ignore = "нужен драйвер Vulkan"]
    fn no_black_wedge_under_box() {
        let options = GpuOptions {
            validation: true,
            gpu: None,
        };
        let space = include_str!("../../../scenes/3d/space.rspace").replacen(
            "version: 1,",
            "version: 1,\n    camera: Some((eye: (1.8, 0.3, 0.4), look_at: (2.733, 0.178, 0.74))),",
            1,
        );
        let mut scene = hollow_side();
        (scene.width, scene.height) = (960, 504);
        scene.files.space = Some(space.into());
        let frame = render_headless(&options, &scene).expect("кадр");
        let black = frame
            .image
            .rgba
            .chunks(4)
            .filter(|p| p[..3].iter().all(|&c| c < 12))
            .count();
        eprintln!("чёрных пикселей: {black}");
        assert!(black < 50, "чёрных пикселей {black}");
    }

    /// Сцена «3D» в половинном и трёх четвертях разрешения (7.14, встроенная Radeon):
    /// растянутый кадр похож на полный — отличается в основном по краям форм, без
    /// сдвига картинки и без чёрных или пустых мест.
    #[test]
    #[ignore = "нужен драйвер Vulkan"]
    fn space_scale_matches_full() {
        let options = GpuOptions {
            validation: true,
            gpu: None,
        };
        let mut scene = hollow_side();
        (scene.width, scene.height) = (641, 361);
        let full = render_headless(&options, &scene).expect("полный кадр");
        for scale in [crate::SpaceScale::ThreeQuarters, crate::SpaceScale::Half] {
            SPACE_SCALE.set(scale);
            let small = render_headless(&options, &scene);
            SPACE_SCALE.set(crate::SpaceScale::Full);
            let small = small.expect("уменьшенный кадр");
            let (changed, worst, mean) = image_diff(&full.image, &small.image);
            let share = changed as f64 / f64::from(scene.width * scene.height);
            eprintln!(
                "{}: отличается {changed} пикселей ({:.1} %), наибольшая разница {worst}, \
                 средняя {mean:.2}",
                scale.title(),
                share * 100.0
            );
            assert!(mean < 3.0, "{}: средняя разница {mean:.2}", scale.title());
            assert!(share < 0.25, "{}: отличается {share:.3}", scale.title());
        }
    }

    /// Режим «треугольники» (8.20б): формы рисуются сетками, кадр почти тот же, что лучами,
    /// без ошибок Vulkan; формы с сетками уходят из лучей глаза в заменители для теней.
    #[test]
    #[ignore = "нужен драйвер Vulkan"]
    fn triangles_look_like_rays() {
        let options = GpuOptions {
            validation: true,
            gpu: None,
        };
        // Как на ПК: с MSAA (без него края полигонов «лесенкой», а у лучей сглажены).
        let scene = HeadlessScene {
            msaa: Msaa::X4,
            ..hollow_side()
        };
        let errors = validation_error_count();
        let rays = render_headless(&options, &scene).expect("кадр лучами");
        TRIANGLES.set(true);
        // Углы по формам, как у лучей: углы из поля проверяет
        // `triangles_ao_from_field_stays_close`.
        EXACT_NEAR_AO.set(true);
        let triangles = render_headless(&options, &scene);
        // Без карты теней солнца (8.20в): тени солнца лучами по заменителям.
        NO_SHADOW_MAPS.set(true);
        let traced = render_headless(&options, &scene);
        NO_SHADOW_MAPS.set(false);
        EXACT_NEAR_AO.set(false);
        TRIANGLES.set(false);
        let triangles = triangles.expect("кадр треугольниками");
        let traced = traced.expect("кадр треугольниками без карты солнца");
        assert_eq!(validation_error_count(), errors, "ошибки проверки Vulkan");
        let stats = triangles.space_stats.expect("числа кадра 3D");
        let (unique, count) = stats.shape_meshes.expect("сетки построены");
        // Формы ушли из лучей глаза в заменители (только тени).
        let ray_stats = rays.space_stats.expect("числа кадра 3D лучами");
        let pixels = (scene.width * scene.height) as usize;
        let strong = |a: &FrameImage, b: &FrameImage| {
            a.rgba
                .chunks(4)
                .zip(b.rgba.chunks(4))
                .filter(|(a, b)| {
                    a.iter()
                        .zip(b.iter())
                        .take(3)
                        .map(|(x, y)| u32::from(x.abs_diff(*y)))
                        .sum::<u32>()
                        > 48
                })
                .count()
        };
        // Сетки сравниваются с лучами при тенях лучами: так видна разница самих форм.
        let (changed, worst, mean) = image_diff(&rays.image, &traced.image);
        let shapes_strong = strong(&rays.image, &traced.image);
        let (by_map, _, map_mean) = image_diff(&traced.image, &triangles.image);
        let map_strong = strong(&traced.image, &triangles.image);
        eprintln!(
            "сеток {unique}, треугольников {count}; заменителей лучами {}, треугольниками {}; \
             отличается {changed} пикселей из {pixels} (сильно {shapes_strong}), средняя \
             {mean:.3}, худшая {worst}; карта солнца меняет {by_map} (сильно {map_strong}), \
             средняя {map_mean:.3}",
            ray_stats.frame.proxies, stats.frame.proxies,
        );
        assert!(unique > 0 && count > 0);
        assert!(stats.frame.proxies > ray_stats.frame.proxies);
        assert!(
            changed > 0,
            "кадр треугольниками совпал с лучами: сетки не рисуются?"
        );
        // Сильно отличаются только края: сетка отходит от формы до 4 мм, и силуэты дыр
        // полой коробки сдвигаются на пиксель (на этом виде около 2 %).
        assert!(
            shapes_strong * 33 < pixels,
            "сильно отличается {shapes_strong} пикселей из {pixels}"
        );
        // Карта солнца (8.20в) действует, но кадр не ломает. Тени по ней жёсткие там, где
        // свет и правда проходит: мягкие тени лучами (SDF) темнят и точки рядом с
        // заслоняющим, поэтому внутри полой коробки по карте светлее (проверено на
        // процессоре жёсткими лучами по формам: там светло). На этом виде около 6 %.
        assert!(by_map > 0, "карта теней солнца не действует");
        assert!(
            map_strong * 10 < pixels,
            "карта солнца сильно меняет {map_strong} пикселей из {pixels}"
        );
    }

    /// Сплошные материалы на треугольниках (Мт.4): в режиме «треугольники» формы сцены
    /// «материалы» рисуются сетками, а деталь, в осях которой лежит кусок материала,
    /// находится среди заменителей для теней. Рисунок тот же, что лучами: кольца и сучки
    /// на месте, а не в осях мира.
    #[test]
    #[ignore = "нужен драйвер Vulkan"]
    fn solid_materials_on_triangles_look_like_rays() {
        let options = GpuOptions {
            validation: true,
            gpu: None,
        };
        let space = include_str!("../../../scenes/3d/materials.rspace").replacen(
            "camera: Some((eye: (0.2, 1.7, 3.6), look_at: (0.0, 0.35, -0.6)))",
            "camera: Some((eye: (-0.9, 0.9, 2.1), look_at: (-0.9, 0.1, 0.8)))",
            1,
        );
        let scene = HeadlessScene {
            msaa: Msaa::X4,
            time: 0.0,
            files: crate::UserFiles {
                space: Some(space.into()),
                space_dir: Some(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenes/3d").into()),
                ..Default::default()
            },
            ..hollow_side()
        };
        let errors = validation_error_count();
        EXACT_NEAR_AO.set(true);
        NO_SHADOW_MAPS.set(true);
        let rays = render_headless(&options, &scene);
        TRIANGLES.set(true);
        let triangles = render_headless(&options, &scene);
        TRIANGLES.set(false);
        NO_SHADOW_MAPS.set(false);
        EXACT_NEAR_AO.set(false);
        let (rays, triangles) = (
            rays.expect("кадр лучами"),
            triangles.expect("кадр треугольниками"),
        );
        assert_eq!(validation_error_count(), errors, "ошибки проверки Vulkan");
        let stats = triangles.space_stats.expect("числа кадра 3D");
        assert!(
            stats.shape_meshes.is_some_and(|(n, _)| n > 0),
            "сетки построены"
        );
        if let Ok(dir) = std::env::var("REYVEC_PATH_DUMP") {
            let _ = std::fs::write(format!("{dir}/materials-rays.rgba"), &rays.image.rgba);
            let _ = std::fs::write(
                format!("{dir}/materials-triangles.rgba"),
                &triangles.image.rgba,
            );
        }
        let pixels = (scene.width * scene.height) as usize;
        let strong = rays
            .image
            .rgba
            .chunks(4)
            .zip(triangles.image.rgba.chunks(4))
            .filter(|(a, b)| {
                a.iter()
                    .zip(b.iter())
                    .take(3)
                    .map(|(x, y)| u32::from(x.abs_diff(*y)))
                    .sum::<u32>()
                    > 48
            })
            .count();
        let (changed, worst, mean) = image_diff(&rays.image, &triangles.image);
        eprintln!(
            "материалы треугольниками: отличается {changed} из {pixels} (сильно {strong}), \
             средняя {mean:.3}, худшая {worst}"
        );
        // Сильно отличаются только края и дно выреза (тень в нём от сетки другая): на
        // lavapipe 1,2 % и средняя 1,4. Без поиска детали среди заменителей кусок в осях
        // мира — 4,8 % и средняя 7,5.
        assert!(
            strong * 40 < pixels,
            "сильно отличается {strong} из {pixels}"
        );
        assert!(mean < 3.0, "средняя разница {mean:.2}");
    }

    /// Ящики завода вблизи (снимок Романа, 8.20к): в режиме «треугольники» на гранях,
    /// видных вскользь, нормаль сетки переворачивалась внутрь, и куски граней чернели.
    /// Тёмных пикселей на ящике не больше, чем у лучей.
    #[test]
    #[ignore = "нужен драйвер Vulkan"]
    fn triangles_boxes_have_no_black_wedges() {
        let options = GpuOptions {
            validation: true,
            gpu: None,
        };
        let space = include_str!("../../../scenes/3d/factory.rspace").replacen(
            "camera: Some((eye: (0.0, 22.0, 30.0), look_at: (0.0, 0.0, 2.0))),",
            "camera: Some((eye: (-3.3, 1.8, 19.2), look_at: (-1.785, 0.676, 16.867))),",
            1,
        );
        assert!(
            space.contains("-3.3, 1.8"),
            "камера завода в файле сменилась"
        );
        let scene = HeadlessScene {
            width: 960,
            height: 505,
            time: 1.0,
            shader_error: false,
            scene: DemoScene::Space,
            msaa: Msaa::X4,
            perceptual_edges: false,
            fill: crate::FillMode::default(),
            zoom: false,
            files: crate::UserFiles {
                space: Some(space.into()),
                space_dir: Some(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenes/3d").into()),
                ..Default::default()
            },
        };
        // Ящик в кадре 960×505 и почти чёрные пиксели на нём.
        let dark = |image: &FrameImage| {
            let mut count = 0;
            for y in 205..315 {
                for x in 450..575 {
                    let i = (y * image.width as usize + x) * 4;
                    if image.rgba[i..i + 3].iter().all(|&c| c < 25) {
                        count += 1;
                    }
                }
            }
            count
        };
        let rays = render_headless(&options, &scene).expect("кадр лучами");
        TRIANGLES.set(true);
        let triangles = render_headless(&options, &scene);
        TRIANGLES.set(false);
        let triangles = triangles.expect("кадр треугольниками");
        let (rays, triangles) = (dark(&rays.image), dark(&triangles.image));
        eprintln!("ящик завода: тёмных пикселей лучами {rays}, треугольниками {triangles}");
        assert!(
            triangles <= rays + 20,
            "лучами {rays}, треугольниками {triangles}"
        );
    }

    /// Затенение в углах только по полю в режиме «треугольники» (8.20г) меняет картинку
    /// чуть-чуть, как «углы из поля» у лучей (`ao_from_field_stays_close`).
    #[test]
    #[ignore = "нужен драйвер Vulkan"]
    fn triangles_ao_from_field_stays_close() {
        let options = GpuOptions {
            validation: true,
            gpu: None,
        };
        TRIANGLES.set(true);
        let field = render_headless(&options, &hollow_side());
        EXACT_NEAR_AO.set(true);
        let exact = render_headless(&options, &hollow_side());
        EXACT_NEAR_AO.set(false);
        TRIANGLES.set(false);
        let field = field.expect("кадр с углами из поля");
        let exact = exact.expect("кадр с углами по формам");
        let (changed, worst, mean) = image_diff(&exact.image, &field.image);
        eprintln!(
            "углы треугольниками из поля: {changed} пикселей, наибольшая {worst}, средняя {mean:.3}"
        );
        let total = exact.image.rgba.len() / 4;
        assert!(changed > 0, "углы из поля не действуют");
        assert!(
            changed * 20 < total,
            "отличаются {changed} пикселей из {total}"
        );
        assert!(mean < 1.0, "средняя разница {mean}");
    }

    /// Сглаживание 3D по картинке (8.12а): без ошибок Vulkan в полном и половинном
    /// разрешении, прямо в окно и через кадр сцены; у большинства пикселей, где лучи краёв
    /// меняют кадр (против кадра, где лучи краёв берут середину пикселя), сглаживание по
    /// картинке сдвигает цвет к лучам, а меняет оно не намного больше пикселей, чем лучи.
    #[test]
    #[ignore = "нужен драйвер Vulkan"]
    fn post_aa_is_closer_to_ray_edges() {
        let options = GpuOptions {
            validation: true,
            gpu: None,
        };
        let mut scene = hollow_side();
        (scene.width, scene.height) = (641, 361);
        for (scale, direct) in [
            (crate::SpaceScale::Full, true),
            (crate::SpaceScale::Full, false),
            (crate::SpaceScale::Half, true),
        ] {
            SPACE_SCALE.set(scale);
            NO_DIRECT.set(!direct);
            let errors = validation_error_count();
            let rays = render_headless(&options, &scene);
            EDGE_PROBE.set(crate::EdgeProbe::NoSubRays);
            let rough = render_headless(&options, &scene);
            EDGE_PROBE.set(crate::EdgeProbe::Off);
            POST_AA.set(true);
            let post = render_headless(&options, &scene);
            POST_AA.set(false);
            NO_DIRECT.set(false);
            SPACE_SCALE.set(crate::SpaceScale::Full);
            let rays = rays.expect("кадр с лучами краёв");
            let rough = rough.expect("кадр без доп. лучей");
            let post = post.expect("кадр со сглаживанием по картинке");
            assert_eq!(validation_error_count(), errors, "ошибки проверки Vulkan");
            let (rough_changed, _, rough_mean) = image_diff(&rays.image, &rough.image);
            let (post_changed, post_worst, post_mean) = image_diff(&rays.image, &post.image);
            let (smoothed, _, _) = image_diff(&rough.image, &post.image);
            eprintln!(
                "{}, {}: без сглаживания — отличается {rough_changed} пикселей, средняя \
                 {rough_mean:.3}; по картинке — {post_changed}, средняя {post_mean:.3}, \
                 худшая {post_worst}; по картинке изменено {smoothed}",
                scale.title(),
                if direct {
                    "прямо в окно"
                } else {
                    "через сцену"
                },
            );
            assert!(smoothed > 0, "сглаживание по картинке ничего не изменило");
            // Средняя разница — плохая мера: сглаживание по картинке смешивает цвет иначе,
            // чем лучи (на глаз ступеньки так же сглажены, но смесь у края другая). Мера —
            // доля пикселей, где лучи меняют кадр, а сглаживание по картинке сдвигает цвет к
            // лучам.
            let toward = rough
                .image
                .rgba
                .chunks(4)
                .zip(post.image.rgba.chunks(4))
                .zip(rays.image.rgba.chunks(4))
                .filter(|((r, p), t)| {
                    let d = |a: &[u8]| -> u32 {
                        a.iter()
                            .zip(t.iter())
                            .take(3)
                            .map(|(x, y)| u32::from(x.abs_diff(*y)))
                            .sum()
                    };
                    d(r) > 6 && d(p) < d(r)
                })
                .count();
            let rough_edges = rough
                .image
                .rgba
                .chunks(4)
                .zip(rays.image.rgba.chunks(4))
                .filter(|(r, t)| {
                    r.iter()
                        .zip(t.iter())
                        .take(3)
                        .map(|(x, y)| u32::from(x.abs_diff(*y)))
                        .sum::<u32>()
                        > 6
                })
                .count();
            eprintln!("ближе к лучам {toward} из {rough_edges} пикселей, где лучи меняют кадр");
            assert!(toward * 2 > rough_edges, "{toward} из {rough_edges}");
            if scale == crate::SpaceScale::Full {
                // Меняются только пиксели у краёв: их не больше, чем пикселей, где лучи
                // краёв что-то меняют, с запасом на соседей ступенек.
                assert!(
                    smoothed <= rough_changed * 3,
                    "{smoothed} > 3 × {rough_changed}"
                );
            }
        }
    }

    /// Прямой вывод «3D» в окно (7.20а): кадр без картинки сцены с MSAA и без прохода
    /// «сцена» тот же, что через неё, — в полном разрешении 3D и в половинном, с MSAA и без.
    /// Отличия только от округления цвета в кадре сцены (компактный формат B10G11R11):
    /// почти у каждого пикселя на ступень, не больше чем на 3 из 255 (lavapipe). Прямой
    /// вывод этого округления не делает.
    #[test]
    #[ignore = "нужен драйвер Vulkan"]
    fn space_direct_output_matches_scene_pass() {
        let options = GpuOptions {
            validation: true,
            gpu: None,
        };
        let mut scene = hollow_side();
        (scene.width, scene.height) = (641, 361);
        for (scale, msaa) in [
            (crate::SpaceScale::Full, Msaa::Off),
            (crate::SpaceScale::Full, Msaa::X2),
            (crate::SpaceScale::Half, Msaa::X2),
        ] {
            scene.msaa = msaa;
            SPACE_SCALE.set(scale);
            let errors = validation_error_count();
            let direct = render_headless(&options, &scene);
            NO_DIRECT.set(true);
            let old = render_headless(&options, &scene);
            NO_DIRECT.set(false);
            SPACE_SCALE.set(crate::SpaceScale::Full);
            let (direct, old) = (direct.expect("прямой вывод"), old.expect("через сцену"));
            assert_eq!(validation_error_count(), errors, "ошибки проверки Vulkan");
            let (changed, worst, mean) = image_diff(&old.image, &direct.image);
            eprintln!(
                "{} {msaa:?}: отличается {changed} пикселей, наибольшая разница {worst}, \
                 средняя {mean:.3}",
                scale.title()
            );
            for (name, img) in [("прямой", &direct), ("через сцену", &old)] {
                if let Some(t) = &img.gpu_timings {
                    eprintln!("  {name}: {}", t.describe());
                }
            }
            assert!(worst <= 4, "{}: наибольшая разница {worst}", scale.title());
            assert!(mean < 1.5, "{}: средняя разница {mean:.3}", scale.title());
            // Пути и правда разные: у прямого вывода нет прохода «сцена», у прежнего — есть.
            for (img, want) in [(&direct, false), (&old, true)] {
                if let Some(t) = &img.gpu_timings {
                    let names: Vec<_> = t.passes.iter().map(|p| p.name).collect();
                    assert_eq!(names.contains(&"сцена"), want, "проходы: {names:?}");
                }
            }
        }
    }

    /// Убирает из снимка неподвижную фигуру у стола в комнате (ближайшую к точке
    /// (−0,45; −0,45)): как будто её убрали из файла сцены.
    fn remove_still_near_table(scene: &mut reyvec_frame::Scene) {
        let mut dynamic = 0u32;
        let mut best: Option<(usize, f64)> = None;
        for (i, item) in scene.items.iter().enumerate() {
            match item {
                SceneItem::BeginDynamic => dynamic += 1,
                SceneItem::EndDynamic => dynamic = dynamic.saturating_sub(1),
                SceneItem::Shape(instance) if dynamic == 0 => {
                    let t = instance.transform.translation();
                    let d = (t.x + 0.45).hypot(t.y + 0.45);
                    if best.is_none_or(|(_, b)| d < b) {
                        best = Some((i, d));
                    }
                }
                _ => {}
            }
        }
        if let Some((i, _)) = best {
            scene.items.remove(i);
        }
    }

    /// Перепекание поля на месте (7.18г) на видеокарте: поле испеклось по кадру до
    /// правки, потом из уровня убрали неподвижную фигуру — кадр перепекает кусок вокруг
    /// неё и грузит его в картинки поля до лучей. Картинка — та же, что у SDF и у поля,
    /// испечённого целиком уже без неё; без ошибок проверки Vulkan.
    #[test]
    #[ignore = "нужен драйвер Vulkan"]
    fn level_field_patch_matches_full_bake() {
        let options = GpuOptions {
            validation: true,
            gpu: None,
        };
        let scene = HeadlessScene {
            width: 640,
            height: 360,
            time: 1.0,
            shader_error: false,
            scene: DemoScene::File,
            msaa: Msaa::X4,
            perceptual_edges: false,
            fill: crate::FillMode::Triangles,
            zoom: false,
            files: crate::UserFiles::default(),
        };
        let play = HeadlessPlay {
            start: Some([-0.6, -0.5]),
            ..Default::default()
        };
        let errors = validation_error_count();
        LEVEL_VIEW.set(true);
        LEVEL_EDIT.set(Some(remove_still_near_table));
        let sdf = render_headless_play(&options, &scene, Some(&play));
        LEVEL_RENDER.set(crate::LevelRender::Field);
        let whole = render_headless_play(&options, &scene, Some(&play));
        LEVEL_WARM.set(true);
        let patched = render_headless_play(&options, &scene, Some(&play));
        LEVEL_WARM.set(false);
        LEVEL_EDIT.set(None);
        let unedited = render_headless_play(&options, &scene, Some(&play));
        LEVEL_RENDER.set(crate::LevelRender::Sdf);
        LEVEL_VIEW.set(false);
        // Убранная фигура видна в кадре: иначе одинаковые картинки ничего не доказывают
        // (без загрузки куска она осталась бы в картинке поля).
        let unedited = unedited.expect("кадр без правки");
        let (changed, _, _) = image_diff(&unedited.image, &patched.as_ref().expect("кадр").image);
        assert!(
            changed > 200,
            "убранная фигура не видна: {changed} пикселей"
        );
        let (sdf, whole, patched) = (
            sdf.expect("кадр SDF"),
            whole.expect("кадр с полем целиком"),
            patched.expect("кадр с перепечённым полем"),
        );
        assert_eq!(validation_error_count(), errors, "ошибки валидации Vulkan");
        eprintln!("поле по кускам: {:?}", patched.level_field);
        let crate::LevelFieldStatus::Ready {
            patched: Some(p), ..
        } = patched.level_field
        else {
            panic!("поле не перепеклось на месте: {:?}", patched.level_field);
        };
        assert!(p.pieces >= 1 && p.points > 0, "{p:?}");
        let pixels = (sdf.image.width * sdf.image.height) as usize;
        let (changed, worst, mean) = image_diff(&whole.image, &patched.image);
        eprintln!(
            "по кускам против целиком: {changed} пикселей, наибольшая {worst}, средняя {mean:.3}"
        );
        assert!(
            changed * 1000 <= pixels,
            "по кускам и целиком — одна картинка"
        );
        let (changed, worst, mean) = image_diff(&sdf.image, &patched.image);
        eprintln!(
            "по кускам против SDF: {changed} пикселей, наибольшая {worst}, средняя {mean:.2}"
        );
        assert!(
            changed * 1000 <= pixels * 25 && mean < 1.0,
            "по кускам — та же картинка, что у SDF"
        );
    }

    /// 2.5D-вид уровня (7.9): встроенный уровень из файла рисуется объёмом — кадр не
    /// пустой и не плоский (много разных цветов), без ошибок валидации.
    #[test]
    #[ignore = "нужен драйвер Vulkan"]
    fn level_view_draws_volume() {
        let options = GpuOptions {
            validation: true,
            gpu: None,
        };
        let scene = HeadlessScene {
            width: 640,
            height: 360,
            time: 1.0,
            shader_error: false,
            scene: DemoScene::File,
            msaa: Msaa::X4,
            perceptual_edges: false,
            fill: crate::FillMode::Triangles,
            zoom: false,
            files: crate::UserFiles::default(),
        };
        // Комната, подъёмник в коридоре и склон в конце.
        let plays = [
            ("room", 1.0, [-0.6, -0.5]),
            ("lift", 3.0, [9.6, 0.6]),
            ("slope", 1.0, [14.2, 0.2]),
            // У левой стены (7.18в): левая треть вида — за краем уровня и за сеткой поля
            // уровня; там не должно появиться стены, которой нет.
            ("left", 1.0, [-1.75, 0.0]),
        ];
        for (name, time, start) in plays {
            let scene = HeadlessScene {
                time,
                ..scene.clone()
            };
            let play = HeadlessPlay {
                start: Some(start),
                ..Default::default()
            };
            let flat = render_headless_play(&options, &scene, Some(&play)).expect("плоский кадр");
            LEVEL_VIEW.set(true);
            let volume = render_headless_play(&options, &scene, Some(&play));
            LEVEL_RENDER.set(crate::LevelRender::Triangles);
            let triangles = render_headless_play(&options, &scene, Some(&play));
            LEVEL_RENDER.set(crate::LevelRender::Field);
            let field = render_headless_play(&options, &scene, Some(&play));
            LEVEL_RENDER.set(crate::LevelRender::Sdf);
            LEVEL_VIEW.set(false);
            let volume = volume.expect("объёмный кадр");
            let triangles = triangles.expect("объёмный кадр треугольниками");
            let field = field.expect("объёмный кадр с полем уровня");
            assert_eq!(validation_error_count(), 0, "ошибки валидации Vulkan");
            // Поле уровня (7.18в): готово с первого кадра (без потока загрузки печётся в
            // кадре), неподвижное в нём, подвижное формами, и картинка та же, что у SDF.
            eprintln!("{name}: поле уровня {:?}", field.level_field);
            let crate::LevelFieldStatus::Ready {
                plates,
                solids,
                shapes,
                ..
            } = field.level_field
            else {
                panic!("{name}: поле уровня не готово: {:?}", field.level_field);
            };
            assert!(
                plates > 50 && solids > 20 && shapes > 0,
                "{name}: {:?}",
                field.level_field
            );
            let field_stats = field.space_stats.expect("счётчики кадра с полем");
            eprintln!("{name}: счётчики с полем {field_stats:?}");
            assert!(
                field_stats.objects < stats_objects(&volume),
                "{name}: с полем объектов не меньше"
            );
            let (changed, worst, mean) = image_diff(&volume.image, &field.image);
            let pixels = (field.image.width * field.image.height) as usize;
            eprintln!(
                "{name}: поле против SDF: отличается {changed} пикселей из {pixels}, \
                 наибольшая {worst}, средняя {mean:.2}"
            );
            if let Some(t) = &field.gpu_timings {
                eprintln!("{name}, поле: {}", t.describe());
            }
            // Неподвижные стопки в поле — в одной плоскости, а не через 2 мм: отличия в
            // пиксель по краям деталей (корешки книг, картинка на полке) и полутени в
            // пределах нескольких ступеней.
            let field_same = changed * 1000 <= pixels * 25 && mean < 1.0;
            // Счётчики панели (7.18б): плоский кадр их не имеет, объёмный — имеет, с
            // объектами, без переполнения и с прочитанным с видеокарты числом краёв.
            assert!(
                flat.space_stats.is_none(),
                "{name}: у плоского кадра нет счётчиков 3D"
            );
            let stats = volume.space_stats.expect("счётчики объёмного кадра");
            eprintln!("{name}: счётчики {stats:?}");
            assert!(stats.objects > 0 && stats.words > 0, "{name}: {stats:?}");
            assert_eq!(stats.dropped, 0, "{name}: {stats:?}");
            assert_eq!(stats.overflow, None, "{name}: {stats:?}");
            assert!(
                stats.edge_pixels.is_some_and(|n| n > 0 && n < stats.pixels),
                "{name}: пиксели края {:?} из {}",
                stats.edge_pixels,
                stats.pixels
            );
            // Треугольники рисуют тот же уровень: картинка близка к формам SDF (отличия —
            // тени и углы, у краёв фигур).
            let (_, _, mean) = image_diff(&volume.image, &triangles.image);
            eprintln!("{name}: треугольники против SDF, средняя разница {mean:.1}");
            // Время проходов (на lavapipe — только для сравнения двух способов).
            for (kind, f) in [("SDF", &volume), ("треугольники", &triangles)] {
                if let Some(t) = &f.gpu_timings {
                    eprintln!("{name}, {kind}: {}", t.describe());
                }
            }
            assert!(
                mean < 20.0,
                "{name}: треугольники не похожи на SDF ({mean:.1})"
            );
            if let Ok(dir) = std::env::var("PPM_DIR") {
                for (kind, f) in [
                    ("flat", &flat),
                    ("volume", &volume),
                    ("triangles", &triangles),
                    ("field", &field),
                ] {
                    let mut out =
                        format!("P6 {} {} 255\n", f.image.width, f.image.height).into_bytes();
                    for px in f.image.rgba.chunks(4) {
                        out.extend_from_slice(&px[..3]);
                    }
                    std::fs::write(format!("{dir}/level-{name}-{kind}.ppm"), out).expect("ppm");
                }
            }
            assert!(
                field_same,
                "{name}: поле рисует не то, что SDF (снимки — PPM_DIR=папка)"
            );
            let (changed, _, mean) = image_diff(&flat.image, &volume.image);
            let mut colors = std::collections::HashSet::new();
            for px in volume.image.rgba.chunks(4) {
                colors.insert([px[0] >> 3, px[1] >> 3, px[2] >> 3]);
            }
            eprintln!(
                "{name}: отличается {changed} пикселей, средняя {mean:.1}, цветов {}",
                colors.len()
            );
            assert!(mean > 5.0, "{name}: объёмный кадр такой же, как плоский");
            assert!(colors.len() > 100, "{name}: мало цветов: {}", colors.len());
        }
    }

    fn stats_objects(f: &HeadlessImage) -> u32 {
        f.space_stats.map_or(0, |s| s.objects)
    }

    /// Тени от карт ламп (7.18е): в 2.5D-виде треугольниками карты дают тень, без ошибок
    /// Vulkan, и там, где они затеняют гладкую без них картинку, нет грубых скачков между
    /// соседними точками. Прежние ступени полутени этот тест НЕ отличает: при 640×360 они
    /// мельче его порога, и прежний фильтр его тоже проходит. Их смотреть глазом на снимках
    /// с картами и без (PPM_DIR=папка).
    #[test]
    #[ignore = "нужен драйвер Vulkan"]
    fn level_view_map_shadows() {
        let options = GpuOptions {
            validation: true,
            gpu: None,
        };
        let mut jumps = 0usize;
        let mut pairs = 0usize;
        // Комната (висячая лампа и шар-светильник) в двух фазах качания лампы и у левой стены.
        for (time, start) in [
            (1.0, [-0.6, -0.5]),
            (0.8, [-0.6, -0.5]),
            (1.0, [-1.75, 0.0]),
        ] {
            let scene = HeadlessScene {
                width: 640,
                height: 360,
                time,
                shader_error: false,
                scene: DemoScene::File,
                msaa: Msaa::X4,
                perceptual_edges: false,
                fill: crate::FillMode::Triangles,
                zoom: false,
                files: crate::UserFiles::default(),
            };
            let play = HeadlessPlay {
                start: Some(start),
                level: Some(crate::LevelRender::Triangles),
                ..Default::default()
            };
            let maps = render_headless_play(&options, &scene, Some(&play)).expect("кадр");
            NO_SHADOW_MAPS.set(true);
            let bare = render_headless_play(&options, &scene, Some(&play));
            NO_SHADOW_MAPS.set(false);
            let bare = bare.expect("кадр без карт");
            assert_eq!(validation_error_count(), 0, "ошибки валидации Vulkan");
            let (w, h) = (maps.image.width as usize, maps.image.height as usize);
            let at = |img: &HeadlessImage, x: usize, y: usize| {
                let i = (y * w + x) * 4;
                img.image.rgba[i..i + 3]
                    .iter()
                    .map(|&v| i32::from(v))
                    .sum::<i32>()
            };
            // Точка тени карт: без карт ярче, и без карт вокруг гладко (не край формы).
            let shaded = |x: usize, y: usize| {
                let b = at(&bare, x, y);
                b - at(&maps, x, y) > 12
                    && (x + 1 >= w || (at(&bare, x + 1, y) - b).abs() <= 6)
                    && (y + 1 >= h || (at(&bare, x, y + 1) - b).abs() <= 6)
            };
            let (mut j, mut n) = (0, 0);
            for y in 0..h - 1 {
                for x in 0..w - 1 {
                    if !shaded(x, y) {
                        continue;
                    }
                    for (nx, ny) in [(x + 1, y), (x, y + 1)] {
                        if shaded(nx, ny) {
                            n += 1;
                            if (at(&maps, nx, ny) - at(&maps, x, y)).abs() >= 24 {
                                j += 1;
                            }
                        }
                    }
                }
            }
            eprintln!("время {time}, {start:?}: скачков {j} из {n} пар в тени карт");
            if let Ok(dir) = std::env::var("PPM_DIR") {
                for (kind, f) in [("maps", &maps), ("bare", &bare)] {
                    let mut out = format!("P6 {w} {h} 255\n").into_bytes();
                    for px in f.image.rgba.chunks(4) {
                        out.extend_from_slice(&px[..3]);
                    }
                    std::fs::write(
                        format!("{dir}/penumbra-{time}-{}-{kind}.ppm", start[0]),
                        out,
                    )
                    .expect("ppm");
                }
            }
            jumps += j;
            pairs += n;
        }
        assert!(pairs > 2000, "тени карт почти нет: {pairs} пар");
        assert!(
            jumps * 1000 <= pairs * 5,
            "полутень карт ступенями: {jumps} скачков из {pairs} пар"
        );
    }

    /// Ровные края призм (7.18е2): в 2.5D-виде треугольниками лучи краёв берут свои образцы
    /// MSAA картинки полигонов. Картинка меняется только у краёв (доля точек мала), и у
    /// краёв она ближе к SDF (там края форм сглажены теми же лучами), чем без образцов —
    /// и в полном разрешении 3D (четыре луча), и в половинном (два).
    #[test]
    #[ignore = "нужен драйвер Vulkan"]
    fn level_view_triangle_edges() {
        let options = GpuOptions {
            validation: true,
            gpu: None,
        };
        let scene = HeadlessScene {
            width: 640,
            height: 360,
            time: 1.0,
            shader_error: false,
            scene: DemoScene::File,
            msaa: Msaa::X4,
            perceptual_edges: false,
            fill: crate::FillMode::Triangles,
            zoom: false,
            files: crate::UserFiles::default(),
        };
        for scale in [crate::SpaceScale::Full, crate::SpaceScale::Half] {
            SPACE_SCALE.set(scale);
            let frame = |render, no_msaa: bool| {
                NO_MESH_MSAA.set(no_msaa);
                let play = HeadlessPlay {
                    start: Some([-0.6, -0.5]),
                    level: Some(render),
                    ..Default::default()
                };
                let f = render_headless_play(&options, &scene, Some(&play));
                NO_MESH_MSAA.set(false);
                f.expect("кадр")
            };
            let sdf = frame(crate::LevelRender::Sdf, false);
            let before = frame(crate::LevelRender::Triangles, true);
            let after = frame(crate::LevelRender::Triangles, false);
            SPACE_SCALE.set(crate::SpaceScale::Full);
            assert_eq!(validation_error_count(), 0, "ошибки валидации Vulkan");
            let counts = MESH_COUNTS.get();
            assert!(
                counts.intersects(
                    ash::vk::SampleCountFlags::TYPE_2 | ash::vk::SampleCountFlags::TYPE_4
                ),
                "видеокарта теста не умеет образцы для полигонов: {counts:?}"
            );
            let (w, h) = (sdf.image.width as usize, sdf.image.height as usize);
            let px = |f: &HeadlessImage, x: usize, y: usize| {
                let i = (y * w + x) * 4;
                [0, 1, 2].map(|c| i32::from(f.image.rgba[i + c]))
            };
            let differ =
                |a: [i32; 3], b: [i32; 3]| a.iter().zip(b).map(|(x, y)| (x - y).abs()).sum::<i32>();
            // Края SDF-картинки: соседи заметно отличаются.
            let (mut edges, mut far_before, mut far_after, mut changed) = (0, 0i64, 0i64, 0);
            for y in 1..h - 1 {
                for x in 1..w - 1 {
                    let c = px(&sdf, x, y);
                    let edge = [(x + 1, y), (x - 1, y), (x, y + 1), (x, y - 1)]
                        .iter()
                        .any(|&(nx, ny)| differ(c, px(&sdf, nx, ny)) > 60);
                    if differ(px(&before, x, y), px(&after, x, y)) > 6 {
                        changed += 1;
                    }
                    if edge {
                        edges += 1;
                        far_before += i64::from(differ(c, px(&before, x, y)));
                        far_after += i64::from(differ(c, px(&after, x, y)));
                    }
                }
            }
            let pixels = w * h;
            eprintln!(
                "{scale:?}: образцы {counts:?}; изменилось {changed} точек из {pixels}; \
                 у {edges} точек краёв разница с SDF {far_before} → {far_after}"
            );
            if let Ok(dir) = std::env::var("PPM_DIR") {
                for (kind, f) in [("sdf", &sdf), ("before", &before), ("after", &after)] {
                    let mut out = format!("P6 {w} {h} 255\n").into_bytes();
                    for p in f.image.rgba.chunks(4) {
                        out.extend_from_slice(&p[..3]);
                    }
                    std::fs::write(format!("{dir}/edges-{scale:?}-{kind}.ppm"), out).expect("ppm");
                }
            }
            assert!(
                changed * 1000 >= pixels * 3 && changed * 10 <= pixels,
                "{scale:?}: изменилось {changed} точек из {pixels} — не только края"
            );
            assert!(
                far_after < far_before,
                "{scale:?}: края призм не ближе к SDF: {far_before} → {far_after}"
            );
        }
    }

    /// Щель уже пикселя между полигональными коробками с общей передней гранью (7.18е2,
    /// находка ревью): луч середины пикселя берёт ближайший накрытый образец и щель не
    /// видит, соседи по буферу геометрии одинаковы. Поиск краёв ставит такие пиксели в
    /// список по расхождению образцов (`mesh_mixed`), и лучи края показывают щель по
    /// доле накрытия. Три щели шириной 0,4 пикселя с разным сдвигом внутри пикселя;
    /// без образцов MSAA видна только та, что накрывает середину пикселя. Сравнение — с
    /// кадром, где вместо четырёх коробок одна сплошная.
    #[test]
    #[ignore = "нужен драйвер Vulkan"]
    fn mesh_slit_thinner_than_a_pixel_stays_visible() {
        let options = GpuOptions {
            validation: true,
            gpu: None,
        };
        // Пиксель на передней грани (z 0,01, глаз на z 10, обзор 60°, высота 360). Коробки
        // тонкие: их боковые грани в щелях видны сбоку меньше чем на 0,05 пикселя.
        let p = 2.0 * 9.99 * (30f64).to_radians().tan() / 360.0;
        let edge = |k: f64| (k - 320.0) * p;
        let slits = [(300.0, 0.05), (320.0, 0.3), (340.0, 0.55)].map(|(k, phase)| {
            let left = edge(k) + phase * p;
            (left, left + 0.4 * p)
        });
        let block = |name: &str, from: f64, to: f64| {
            format!(
                "(name: \"{name}\", material: \"белый\", at: ({:.6}, 0.0, 0.0), \
                 mesh: Block(size: ({:.6}, 3.0, 0.02))),",
                (from + to) / 2.0,
                to - from
            )
        };
        let scene_text = |split: bool| {
            let mut meshes = String::from(
                "(name: \"фон\", material: \"чёрный\", at: (0.0, 0.0, -3.0), \
                 mesh: Block(size: (30.0, 30.0, 0.2))),",
            );
            if split {
                let mut from = -4.0;
                for (i, (l, r)) in slits.iter().enumerate() {
                    meshes += &block(&format!("коробка {i}"), from, *l);
                    from = *r;
                }
                meshes += &block("коробка 3", from, 4.0);
            } else {
                meshes += &block("сплошная", -4.0, 4.0);
            }
            format!(
                r#"(
    format: "reyvec-space",
    version: 1,
    camera: Some((eye: (0.0, 0.0, 10.0), look_at: (0.0, 0.0, 0.0))),
    materials: [
        (name: "белый", color: (0.9, 0.9, 0.9)),
        (name: "чёрный", color: (0.02, 0.02, 0.02)),
    ],
    lamps: [
        (at: (0.0, 1.0, 6.0), color: (1.0, 1.0, 1.0), power: 30.0, range: 20.0, bulb: 0.05),
    ],
    objects: [],
    meshes: [{meshes}],
)"#
            )
        };
        let frame = |split: bool, no_msaa: bool| {
            NO_MESH_MSAA.set(no_msaa);
            let scene = HeadlessScene {
                width: 640,
                height: 360,
                time: 1.0,
                shader_error: false,
                scene: DemoScene::Space,
                msaa: Msaa::X4,
                perceptual_edges: false,
                fill: crate::FillMode::default(),
                zoom: false,
                files: crate::UserFiles {
                    space: Some(scene_text(split).into()),
                    ..Default::default()
                },
            };
            let f = render_headless(&options, &scene);
            NO_MESH_MSAA.set(false);
            f.expect("кадр")
        };
        let errors = validation_error_count();
        let whole = frame(false, false);
        let split = frame(true, false);
        let split_one = frame(true, true);
        assert_eq!(validation_error_count(), errors, "ошибки валидации Vulkan");
        // Сдвиги щелей подобраны под стандартные места 4 образцов.
        let counts = MESH_COUNTS.get();
        assert!(
            counts.contains(ash::vk::SampleCountFlags::TYPE_4),
            "видеокарта теста не умеет 4 образца для полигонов: {counts:?}"
        );
        // Насколько щели темнее сплошной коробки, по каждому столбцу у щелей.
        let (w, h) = (whole.image.width as usize, whole.image.height as usize);
        let darker = |f: &HeadlessImage, x: usize| -> i64 {
            (h / 2 - 30..h / 2 + 30)
                .map(|y| {
                    let i = (y * w + x) * 4;
                    (0..3)
                        .map(|c| {
                            i64::from(whole.image.rgba[i + c]) - i64::from(f.image.rgba[i + c])
                        })
                        .sum::<i64>()
                        .max(0)
                })
                .sum()
        };
        let mut report = Vec::new();
        for (k, _) in [(300usize, ()), (320, ()), (340, ())] {
            let ms: i64 = (k - 2..k + 3).map(|x| darker(&split, x)).sum();
            let one: i64 = (k - 2..k + 3).map(|x| darker(&split_one, x)).sum();
            report.push((k, ms, one));
        }
        eprintln!("щели (столбец, с образцами, без): {report:?}");
        if let Ok(dir) = std::env::var("PPM_DIR") {
            for (kind, f) in [("whole", &whole), ("ms", &split), ("one", &split_one)] {
                let mut out = format!("P6 {w} {h} 255\n").into_bytes();
                for px in f.image.rgba.chunks(4) {
                    out.extend_from_slice(&px[..3]);
                }
                std::fs::write(format!("{dir}/slit-{kind}.ppm"), out).expect("ppm");
            }
        }
        // Полная разница одного столбца на 60 строк: сплошной белый против чёрного фона.
        let full = darker(&split_one, 320).max(darker(&split, 320));
        assert!(
            full > 60 * 300,
            "щель у середины пикселя не видна вовсе: {report:?}"
        );
        // Щель в 0,4 пикселя накрывает 1–2 образца из 4; после перевода в sRGB это около
        // пятой части столбца (на lavapipe 7 500–8 100 против 39 000; без поиска краёв по
        // образцам — меньше 120).
        for (k, ms, _) in &report {
            assert!(
                *ms * 100 >= full * 8,
                "щель у столбца {k} с образцами MSAA пропала: {report:?}"
            );
        }
    }

    /// Счётчики лучей (7.18д2): в 2.5D-виде «комнаты» каждый проход считает столько лучей,
    /// сколько пускает, шаги и вычисления сцены сходятся между собой, поле читается только
    /// там, где оно есть, а картинка с ними та же, что без них.
    #[test]
    #[ignore = "нужен драйвер Vulkan"]
    fn level_view_counts_rays() {
        use crate::counters::{
            PASS_AO, PASS_CONE, PASS_EDGE_SHADOWS, PASS_EDGES, PASS_MARCH, PASS_SHADOWS,
            RAY_PASS_NAMES,
        };
        // Каждый край — 4 луча с шагами по сцене: без складок 8.2 (у складки лучи не
        // шагают), и у каждого ненадёжного — свои лучи тени (без 8.2б). Каждый тест идёт в
        // своём потоке, переключатели потом не возвращаются.
        EDGE_CREASES.set(false);
        EDGE_SHADOW_REUSE.set(false);
        let options = GpuOptions {
            validation: true,
            gpu: None,
        };
        let scene = HeadlessScene {
            width: 640,
            height: 360,
            time: 1.0,
            shader_error: false,
            scene: DemoScene::File,
            msaa: Msaa::X4,
            perceptual_edges: false,
            fill: crate::FillMode::Triangles,
            zoom: false,
            files: crate::UserFiles::default(),
        };
        let play = HeadlessPlay {
            start: Some([-0.6, -0.5]),
            ..Default::default()
        };
        LEVEL_VIEW.set(true);
        let plain = render_headless_play(&options, &scene, Some(&play));
        SPACE_COUNTERS.set(true);
        let counted = render_headless_play(&options, &scene, Some(&play));
        LEVEL_RENDER.set(crate::LevelRender::Field);
        let field = render_headless_play(&options, &scene, Some(&play));
        LEVEL_RENDER.set(crate::LevelRender::Sdf);
        SPACE_COUNTERS.set(false);
        LEVEL_VIEW.set(false);
        let plain = plain.expect("кадр без счётчиков");
        let counted = counted.expect("кадр со счётчиками");
        let field = field.expect("кадр с полем и счётчиками");
        assert_eq!(validation_error_count(), 0, "ошибки валидации Vulkan");
        assert!(
            plain.space_stats.expect("счётчики кадра").rays.is_none(),
            "без флажка лучи не считаются"
        );
        let (changed, worst, _) = image_diff(&plain.image, &counted.image);
        eprintln!("счётчики: отличается {changed} пикселей, наибольшая {worst}");
        assert_eq!(changed, 0, "со счётчиками картинка та же");
        for (name, image) in [("SDF", &counted), ("поле", &field)] {
            let stats = image.space_stats.expect("счётчики кадра");
            let rays = stats.rays.expect("лучи посчитаны");
            for (pass, c) in rays.iter().enumerate() {
                eprintln!("{name}, {}: {c:?}", RAY_PASS_NAMES[pass]);
                assert!(
                    c.forms <= c.objects,
                    "{name}, {}: {c:?}",
                    RAY_PASS_NAMES[pass]
                );
                assert!(
                    c.normal <= c.scene,
                    "{name}, {}: {c:?}",
                    RAY_PASS_NAMES[pass]
                );
                assert!(
                    c.objects <= c.scene * u64::from(stats.objects),
                    "{name}, {}: {c:?}",
                    RAY_PASS_NAMES[pass]
                );
                if name == "SDF" {
                    assert_eq!((c.field, c.material), (0, 0), "{name}: поля нет");
                }
            }
            let pixels = u64::from(stats.pixels);
            let (w, h) = (u64::from(scene.width), u64::from(scene.height));
            assert_eq!(rays[PASS_MARCH].rays, pixels, "{name}: луч на пиксель");
            assert_eq!(
                rays[PASS_CONE].rays,
                w.div_ceil(8) * h.div_ceil(8),
                "{name}: конус на квадрат 8×8"
            );
            let march = rays[PASS_MARCH];
            assert!(march.steps >= march.rays, "{name}: {march:?}");
            assert_eq!(march.normal % 4, 0, "{name}: нормаль — 4 вычисления");
            assert!(march.normal <= 4 * march.rays, "{name}: {march:?}");
            let ao = rays[PASS_AO];
            assert!(ao.rays > 0 && ao.rays <= w * h / 4, "{name}: {ao:?}");
            assert_eq!(ao.steps, 11 * ao.rays, "{name}: 11 проб на точку");
            let shadows = rays[PASS_SHADOWS];
            assert!(
                shadows.rays > 0 && shadows.rays <= 2 * w * h / 4,
                "{name}: {shadows:?}"
            );
            let edge_pixels = u64::from(stats.edge_pixels.expect("края посчитаны"));
            assert_eq!(
                rays[PASS_EDGES].rays,
                4 * edge_pixels,
                "{name}: 4 луча на край"
            );
            assert!(rays[PASS_EDGE_SHADOWS].rays > 0, "{name}");
            // Два списка краёв (7.19а): лучи тени — только у ненадёжных, не больше одного
            // на долю света (солнце, углы, две лампы).
            let unreliable = u64::from(stats.edge_unreliable.expect("края посчитаны"));
            assert!(
                unreliable > 0 && unreliable < edge_pixels,
                "{name}: ненадёжных {unreliable} из {edge_pixels}"
            );
            // Угол (1 луч) у каждого ненадёжного пикселя точно, у остальных долей — если
            // есть солнце и лампы.
            assert!(
                rays[PASS_EDGE_SHADOWS].rays >= unreliable
                    && rays[PASS_EDGE_SHADOWS].rays <= 4 * unreliable,
                "{name}: {:?}, ненадёжных {unreliable}",
                rays[PASS_EDGE_SHADOWS]
            );
            // Края по причине (8.11а): каждый пиксель края — ровно одна причина.
            let kinds = stats.edge_kinds.expect("края по причине посчитаны");
            eprintln!("{name}, края: {kinds:?}");
            assert_edge_kinds(&kinds, edge_pixels, name);
            if let Some(t) = &image.gpu_timings {
                eprintln!("{name} со счётчиками: {}", t.describe());
            }
        }
        let rays = field.space_stats.and_then(|s| s.rays).expect("лучи");
        assert!(rays[PASS_MARCH].field > 0, "поле читается");
    }

    /// Счётчики краёв (8.11а) сходятся: причины в сумме дают все пиксели края, почти
    /// невидимых не больше, чем краёв с соседом (у краёв моделей соседа нет).
    fn assert_edge_kinds(k: &crate::EdgeCounts, edge_pixels: u64, name: &str) {
        assert_eq!(k.pixels, edge_pixels, "{name}: {k:?}");
        assert_eq!(
            k.mesh + k.sky + k.material + k.normal + k.depth,
            k.pixels,
            "{name}: {k:?}"
        );
        assert!(k.faint2 <= k.faint8, "{name}: {k:?}");
        assert!(k.faint8 <= k.pixels - k.mesh, "{name}: {k:?}");
    }

    /// Края завода по причине (8.11а): какие края цеха в большинстве и сколько из них
    /// почти не видно. Числа — события, а не время: на любой видеокарте при том же
    /// размере кадра те же. Печатает долю каждой причины для выбора следующих шагов.
    #[test]
    #[ignore = "нужен драйвер Vulkan"]
    fn factory_edges_by_reason() {
        let options = GpuOptions {
            validation: true,
            gpu: None,
        };
        let errors = validation_error_count();
        let scene = HeadlessScene {
            width: 960,
            height: 540,
            time: 1.0,
            shader_error: false,
            scene: DemoScene::Space,
            msaa: Msaa::X4,
            perceptual_edges: false,
            fill: crate::FillMode::default(),
            zoom: false,
            files: crate::UserFiles {
                space: Some(include_str!("../../../scenes/3d/factory.rspace").into()),
                space_dir: Some(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenes/3d").into()),
                ..Default::default()
            },
        };
        let plain = render_headless(&options, &scene).expect("кадр");
        SPACE_COUNTERS.set(true);
        let counted = render_headless(&options, &scene);
        SPACE_COUNTERS.set(false);
        let counted = counted.expect("кадр со счётчиками");
        assert_eq!(validation_error_count(), errors, "ошибки валидации Vulkan");
        let (changed, _, _) = image_diff(&plain.image, &counted.image);
        assert_eq!(changed, 0, "со счётчиками картинка та же");
        let stats = counted.space_stats.expect("числа сцены 3D");
        let edge_pixels = u64::from(stats.edge_pixels.expect("края посчитаны"));
        let k = stats.edge_kinds.expect("края по причине");
        let share = |n: u64| n as f64 * 100.0 / k.pixels.max(1) as f64;
        eprintln!(
            "завод {}×{}: краёв {} ({:.1} % кадра); модели {:.1} %, небо {:.1} %, материал \
             {:.1} %, нормаль {:.1} %, глубина {:.1} %; почти не видно: ≤2/255 {:.1} %, \
             ≤8/255 {:.1} %",
            scene.width,
            scene.height,
            k.pixels,
            k.pixels as f64 * 100.0 / f64::from(stats.pixels),
            share(k.mesh),
            share(k.sky),
            share(k.material),
            share(k.normal),
            share(k.depth),
            share(k.faint2),
            share(k.faint8),
        );
        assert_edge_kinds(&k, edge_pixels, "завод");
        assert!(k.pixels > 1000, "{k:?}");
        if let Some(rays) = stats.rays {
            for (pass, c) in rays.iter().enumerate() {
                let per = |a: u64| a as f64 / c.rays.max(1) as f64;
                eprintln!(
                    "завод, {}: лучей {}, шаг/луч {:.1}, сцена/луч {:.1}, объект/сцена {:.2}, форма/сцена {:.2}",
                    crate::counters::RAY_PASS_NAMES[pass],
                    c.rays,
                    per(c.steps),
                    per(c.scene),
                    c.objects as f64 / c.scene.max(1) as f64,
                    c.forms as f64 / c.scene.max(1) as f64,
                );
            }
        }
        eprintln!("ненадёжных краёв {:?}", stats.edge_unreliable);
        assert_eq!(
            stats.edge_pairs,
            Some(0),
            "без опыта 8.11б — четыре луча у всех"
        );

        // «Края: два луча вдали» (8.11б) с разными порогами (метров при высоте 1080): чем
        // больше порог, тем меньше краёв с двумя лучами; лучей краёв меньше, картинка
        // отличается только на этих краях. С порогом по умолчанию — часть краёв, не все.
        // Замер 960×540 (порог при этой высоте вдвое больше): 2.5 см — 77 % краёв с
        // двумя лучами, 5 см — 13 %, 10 см и больше — ни одного.
        let edge_rays = |s: &crate::demo::SpaceStats| s.rays.map(|r| r[4].rays);
        let mut last = u64::MAX;
        for meters in [0.025, crate::demo::EDGE_FAR_METERS, 0.1] {
            EDGE_FAR.set(meters);
            SPACE_COUNTERS.set(true);
            let far = render_headless(&options, &scene);
            SPACE_COUNTERS.set(false);
            EDGE_FAR.set(0.0);
            let far = far.expect("кадр с двумя лучами вдали");
            assert_eq!(validation_error_count(), errors, "ошибки валидации Vulkan");
            let far_stats = far.space_stats.expect("числа сцены 3D");
            let pairs = u64::from(far_stats.edge_pairs.expect("края посчитаны"));
            assert_eq!(far_stats.edge_pixels, stats.edge_pixels, "те же края");
            let (changed, worst, mean) = image_diff(&plain.image, &far.image);
            eprintln!(
                "два луча дальше {meters} м: {pairs} из {edge_pixels} краёв, лучей краёв \
                 {:?} → {:?}; картинка: отличается {changed} пикселей, худшее {worst}, \
                 среднее {mean:.4}",
                edge_rays(&stats),
                edge_rays(&far_stats),
            );
            assert!(pairs <= last, "{pairs} > {last}");
            if meters == crate::demo::EDGE_FAR_METERS {
                assert!(pairs > 0 && pairs < edge_pixels, "{pairs} из {edge_pixels}");
            }
            last = pairs;
            assert!(changed as u64 <= pairs, "{changed} > {pairs}");
            if let (Some(a), Some(b)) = (edge_rays(&stats), edge_rays(&far_stats)) {
                assert!(pairs == 0 || b < a, "{a} → {b}");
            }
        }
    }

    /// Поле уровня до перебора объектов (7.18д3): та же картинка до байта и те же шаги и
    /// вычисления сцены, что у поля в общем переборе; объектов и форм меньше ровно на
    /// чтения поля, материал первого слоя читается только в точках попадания.
    #[test]
    #[ignore = "нужен драйвер Vulkan"]
    fn level_field_apart_same_picture() {
        use crate::counters::{PASS_EDGES, PASS_MARCH, RAY_PASS_NAMES};
        let options = GpuOptions {
            validation: true,
            gpu: None,
        };
        let scene = HeadlessScene {
            width: 640,
            height: 360,
            time: 1.0,
            shader_error: false,
            scene: DemoScene::File,
            msaa: Msaa::X4,
            perceptual_edges: false,
            fill: crate::FillMode::Triangles,
            zoom: false,
            files: crate::UserFiles::default(),
        };
        // Комната (точка теста уровня), у стола и у полки.
        for start in [[-0.6, -0.5], [0.0, -0.6], [0.4, -0.5]] {
            let play = HeadlessPlay {
                start: Some(start),
                ..Default::default()
            };
            LEVEL_VIEW.set(true);
            LEVEL_RENDER.set(crate::LevelRender::Field);
            let mut frames = Vec::new();
            for (in_loop, counted) in [(true, false), (false, false), (true, true), (false, true)] {
                LEVEL_FIELD_IN_LOOP.set(in_loop);
                SPACE_COUNTERS.set(counted);
                frames.push(render_headless_play(&options, &scene, Some(&play)));
            }
            LEVEL_FIELD_IN_LOOP.set(false);
            SPACE_COUNTERS.set(false);
            LEVEL_RENDER.set(crate::LevelRender::Sdf);
            LEVEL_VIEW.set(false);
            let frames: Vec<HeadlessImage> = frames.into_iter().map(|f| f.expect("кадр")).collect();
            assert_eq!(validation_error_count(), 0, "ошибки валидации Vulkan");
            for (k, what) in [(0, "в переборе"), (1, "до перебора")] {
                if let Some(t) = &frames[k].gpu_timings {
                    eprintln!("{start:?}, поле {what}: {}", t.describe());
                }
            }
            for (a, b, what) in [(0, 1, "без счётчиков"), (2, 3, "со счётчиками")]
            {
                assert!(
                    frames[a].image.rgba == frames[b].image.rgba,
                    "{start:?} {what}: картинка та же до байта"
                );
            }
            let old = frames[2].space_stats.and_then(|s| s.rays).expect("лучи");
            let new = frames[3].space_stats.and_then(|s| s.rays).expect("лучи");
            for (pass, name) in RAY_PASS_NAMES.iter().enumerate() {
                let (o, n) = (old[pass], new[pass]);
                eprintln!("{start:?} {name}: было {o:?}");
                eprintln!("{start:?} {name}: стало {n:?}");
                assert_eq!(
                    (o.rays, o.steps, o.scene, o.normal, o.field),
                    (n.rays, n.steps, n.scene, n.normal, n.field),
                    "{name}"
                );
                assert!(o.field > 0, "{name}: поле читается");
                assert_eq!(n.objects, o.objects - o.field, "{name}");
                assert_eq!(n.forms, o.forms - o.field, "{name}");
                if pass == PASS_MARCH || pass == PASS_EDGES {
                    // Не больше одного чтения на попадание (нормаль — 4 вычисления).
                    assert!(n.material <= n.normal / 4, "{name}: {n:?}");
                } else {
                    assert_eq!(n.material, 0, "{name}: материал только в попадании");
                }
            }
        }
    }

    /// Нормаль одним ближайшим объектом (7.18д5): та же картинка до байта, те же края, лучи,
    /// шаги и вычисления сцены, что у нормали по всей сцене; объектов и форм в
    /// реймарчинге и краях меньше — и у SDF, и у поля.
    #[test]
    #[ignore = "нужен драйвер Vulkan"]
    fn level_view_normal_shortcut_is_exact() {
        use crate::counters::{PASS_EDGES, PASS_MARCH, RAY_PASS_NAMES};
        // Сравнение лучей краёв с прежним способом нормали — на одном и том же наборе лучей
        // с шагами: без складок 8.2.
        EDGE_CREASES.set(false);
        let options = GpuOptions {
            validation: true,
            gpu: None,
        };
        let scene = HeadlessScene {
            width: 640,
            height: 360,
            time: 1.0,
            shader_error: false,
            scene: DemoScene::File,
            msaa: Msaa::X4,
            perceptual_edges: false,
            fill: crate::FillMode::Triangles,
            zoom: false,
            files: crate::UserFiles::default(),
        };
        let starts = [[-0.6, -0.5], [0.4, -0.5]];
        for render in [crate::LevelRender::Sdf, crate::LevelRender::Field] {
            for start in starts {
                let play = HeadlessPlay {
                    start: Some(start),
                    ..Default::default()
                };
                LEVEL_VIEW.set(true);
                LEVEL_RENDER.set(render);
                let mut frames = Vec::new();
                for (full, counted) in [(true, false), (false, false), (true, true), (false, true)]
                {
                    FULL_NORMAL.set(full);
                    SPACE_COUNTERS.set(counted);
                    frames.push(render_headless_play(&options, &scene, Some(&play)));
                }
                FULL_NORMAL.set(false);
                SPACE_COUNTERS.set(false);
                LEVEL_RENDER.set(crate::LevelRender::Sdf);
                LEVEL_VIEW.set(false);
                let frames: Vec<HeadlessImage> =
                    frames.into_iter().map(|f| f.expect("кадр")).collect();
                assert_eq!(validation_error_count(), 0, "ошибки валидации Vulkan");
                let what = format!("{render:?} {start:?}");
                for (k, how) in [(0, "по всей сцене"), (1, "одним объектом")]
                {
                    if let Some(t) = &frames[k].gpu_timings {
                        eprintln!("{what}, нормаль {how}: {}", t.describe());
                    }
                }
                for (a, b) in [(0, 1), (2, 3)] {
                    assert!(
                        frames[a].image.rgba == frames[b].image.rgba,
                        "{what}: картинка та же до байта"
                    );
                    let edges = |f: &HeadlessImage| f.space_stats.and_then(|s| s.edge_pixels);
                    assert_eq!(edges(&frames[a]), edges(&frames[b]), "{what}: те же края");
                }
                let old = frames[2].space_stats.and_then(|s| s.rays).expect("лучи");
                let new = frames[3].space_stats.and_then(|s| s.rays).expect("лучи");
                for (pass, name) in RAY_PASS_NAMES.iter().enumerate() {
                    let (o, n) = (old[pass], new[pass]);
                    assert_eq!(
                        (o.rays, o.steps, o.scene, o.normal),
                        (n.rays, n.steps, n.scene, n.normal),
                        "{what} {name}"
                    );
                    if pass == PASS_MARCH || pass == PASS_EDGES {
                        eprintln!("{what} {name}: было {o:?}");
                        eprintln!("{what} {name}: стало {n:?}");
                        // Порог 92 %: с R5г нормаль не считает плоскости, и полная нормаль
                        // сама стала дешевле (выигрыш у лучей краёв 10 → 9 %).
                        assert!(
                            n.objects * 100 <= o.objects * 92,
                            "{what} {name}: {o:?} → {n:?}"
                        );
                        assert!(n.forms < o.forms, "{what} {name}: {o:?} → {n:?}");
                    } else {
                        assert_eq!(o, n, "{what} {name}: нормали там нет");
                    }
                }
            }
        }
    }

    /// Длинный шаг в пустоте (7.18д4): шагов у грубого прохода и теней меньше, лучей
    /// столько же; картинка почти та же — сдвигаются точки мягких полутеней и затенения
    /// углов (у поля углы чуть светлее: раньше дальняя проба упиралась в размер клетки).
    #[test]
    #[ignore = "нужен драйвер Vulkan"]
    fn level_view_free_step() {
        use crate::counters::{PASS_CONE, PASS_MARCH, PASS_SHADOWS, RAY_PASS_NAMES};
        let options = GpuOptions {
            validation: true,
            gpu: None,
        };
        let scene = HeadlessScene {
            width: 640,
            height: 360,
            time: 1.0,
            shader_error: false,
            scene: DemoScene::File,
            msaa: Msaa::X4,
            perceptual_edges: false,
            fill: crate::FillMode::Triangles,
            zoom: false,
            files: crate::UserFiles::default(),
        };
        for render in [crate::LevelRender::Sdf, crate::LevelRender::Field] {
            let play = HeadlessPlay {
                start: Some([-0.6, -0.5]),
                ..Default::default()
            };
            LEVEL_VIEW.set(true);
            LEVEL_RENDER.set(render);
            let mut frames = Vec::new();
            for (off, counted) in [(true, false), (false, false), (true, true), (false, true)] {
                FREE_OFF.set(off);
                SPACE_COUNTERS.set(counted);
                frames.push(render_headless_play(&options, &scene, Some(&play)));
            }
            FREE_OFF.set(false);
            SPACE_COUNTERS.set(false);
            LEVEL_RENDER.set(crate::LevelRender::Sdf);
            LEVEL_VIEW.set(false);
            let frames: Vec<HeadlessImage> = frames.into_iter().map(|f| f.expect("кадр")).collect();
            assert_eq!(validation_error_count(), 0, "ошибки валидации Vulkan");
            let what = format!("{render:?}");
            for (k, how) in [(0, "шаг по клетке"), (1, "длинный шаг")] {
                if let Some(t) = &frames[k].gpu_timings {
                    eprintln!("{what}, {how}: {}", t.describe());
                }
            }
            let (changed, worst, mean) = image_diff(&frames[0].image, &frames[1].image);
            let pixels = frames[0].image.rgba.len() / 4;
            let far = frames[0]
                .image
                .rgba
                .chunks(4)
                .zip(frames[1].image.rgba.chunks(4))
                .filter(|(a, b)| a.iter().zip(*b).any(|(x, y)| x.abs_diff(*y) > 8))
                .count();
            eprintln!(
                "{what}: больше 2 ступеней {changed}, больше 8 — {far} из {pixels}, \
                 наибольшая {worst}, среднее {mean:.3}"
            );
            assert!(
                far * 2000 <= pixels,
                "{what}: {far} точек сильно отличаются"
            );
            let old = frames[2].space_stats.and_then(|s| s.rays).expect("лучи");
            let new = frames[3].space_stats.and_then(|s| s.rays).expect("лучи");
            for (pass, name) in RAY_PASS_NAMES.iter().enumerate() {
                let (o, n) = (old[pass], new[pass]);
                let per = |c: crate::RayCounts| c.steps as f64 / c.rays.max(1) as f64;
                eprintln!("{what} {name}: шагов на луч {:.2} → {:.2}", per(o), per(n));
                if pass == PASS_MARCH {
                    assert_eq!(o.rays, n.rays, "{what} {name}: луч на пиксель");
                }
            }
            let per = |c: crate::RayCounts| c.steps as f64 / c.rays.max(1) as f64;
            let (oc, nc) = (old[PASS_CONE], new[PASS_CONE]);
            assert!(per(nc) < per(oc) * 0.97, "{what}: грубо {oc:?} → {nc:?}");
            let (os, ns) = (old[PASS_SHADOWS], new[PASS_SHADOWS]);
            assert!(per(ns) <= per(os), "{what}: тени {os:?} → {ns:?}");
            if render == crate::LevelRender::Field {
                assert!(per(ns) < per(os) * 0.92, "{what}: тени {os:?} → {ns:?}");
            }
        }
    }

    /// Пикселей, отличающихся больше чем на 2 ступени, наибольшая разница канала и
    /// средняя разница.
    fn image_diff(a: &FrameImage, b: &FrameImage) -> (usize, u8, f64) {
        let (mut changed, mut worst, mut sum) = (0, 0, 0u64);
        for (a, b) in a.rgba.chunks(4).zip(b.rgba.chunks(4)) {
            let d = a
                .iter()
                .zip(b)
                .map(|(x, y)| x.abs_diff(*y))
                .max()
                .unwrap_or(0);
            worst = worst.max(d);
            sum += u64::from(d);
            if d > 2 {
                changed += 1;
            }
        }
        (changed, worst, sum as f64 / (a.rgba.len() / 4) as f64)
    }

    /// «Углы из поля» (7.10г) меняют картинку чуть-чуть: только у тонких краёв.
    #[test]
    #[ignore = "нужен драйвер Vulkan"]
    fn ao_from_field_stays_close() {
        let options = GpuOptions {
            validation: true,
            gpu: None,
        };
        let exact = render_headless(&options, &hollow_side()).expect("кадр");
        AO_FROM_FIELD.set(true);
        let field = render_headless(&options, &hollow_side());
        AO_FROM_FIELD.set(false);
        let field = field.expect("кадр с углами из поля");
        let (changed, worst, mean) = image_diff(&exact.image, &field.image);
        eprintln!("углы из поля: {changed} пикселей, наибольшая {worst}, средняя {mean:.3}");
        let total = exact.image.rgba.len() / 4;
        assert!(
            changed * 20 < total,
            "отличаются {changed} пикселей из {total}"
        );
        assert!(mean < 1.0, "средняя разница {mean}");
    }

    /// Тени по полю (7.10в) рисуют то же, что точные: поле лишь пропускает точки луча, где
    /// полутени заведомо нет. Полая коробка сбоку — самый трудный вид: луч к солнцу идёт
    /// вдоль стенок, и там, где он перестаёт шагать по полю, сдвиг полос полутени виден
    /// первым.
    #[test]
    #[ignore = "нужен драйвер Vulkan"]
    fn field_shadows_match_exact_ones() {
        let options = GpuOptions {
            validation: true,
            gpu: None,
        };
        let with = render_headless(&options, &hollow_side()).expect("кадр с полем");
        assert!(with.field.is_some(), "поле считалось");
        FIELD_OFF.set(true);
        let without = render_headless(&options, &hollow_side());
        FIELD_OFF.set(false);
        let without = without.expect("кадр без поля");
        assert!(without.field.is_none(), "поле выключено");
        let (changed, worst, _) = image_diff(&with.image, &without.image);
        eprintln!("поле: {changed} пикселей, наибольшая {worst}");
        // Полосы полутени сдвигаются чуть-чуть (до 21 из 255 у стыка стенок на lavapipe),
        // пятен с резкими краями нет. Пропуск свободных проб углов картинку не меняет.
        let total = with.image.rgba.len() / 4;
        assert!(
            changed * 200 < total,
            "отличаются {changed} пикселей из {total}"
        );
        assert!(worst < 48, "наибольшая разница канала {worst}");
    }

    /// Нужен драйвер Vulkan. В CI запускается на программном lavapipe:
    /// `cargo test -p reyvec-gpu -- --include-ignored`.
    /// Интерфейс игры (И.1): скруглённый блок с обводкой и буквы поверх кадра.
    /// Окно 480×270 — четверть экрана 1920×1080, все размеры файла делятся на 4.
    #[test]
    #[ignore = "нужен драйвер Vulkan"]
    fn game_ui_draws_blocks_and_text() {
        const SRC: &str = r#"
            screen Test {
                Rect().size(400, 200).background(#FF0000).radius(80)
                    .border(#0000FF, 16).anchor(top_left, margin: 40)
                Text("Ш").text_size(240).color(#FFFFFF).anchor(bottom_right, margin: 40)
            }
        "#;
        let options = GpuOptions {
            validation: true,
            gpu: None,
        };
        let errors = validation_error_count();
        let plain = render_triangle_headless(&options, 480, 270).expect("кадр без интерфейса");
        tests::GAME_UI.set(Some(SRC));
        let img = render_triangle_headless(&options, 480, 270);
        tests::GAME_UI.set(None);
        let img = img.expect("кадр с интерфейсом");
        assert_eq!(validation_error_count(), errors, "ошибки проверки Vulkan");

        // Блок: окно 10..110 × 10..60, скругление 20, обводка 4 пикселя.
        let center = img.pixel(60, 35);
        assert!(
            center[0] > 250 && center[1] < 5 && center[2] < 5,
            "середина блока {center:?}"
        );
        let border = img.pixel(60, 11);
        assert!(
            border[2] > 250 && border[0] < 5,
            "обводка сверху {border:?}"
        );
        // Угол прямоугольника срезан скруглением: там кадр, как без интерфейса.
        assert_eq!(img.pixel(11, 11), plain.pixel(11, 11), "угол блока");
        // Рядом с блоком интерфейса нет.
        assert_eq!(img.pixel(130, 35), plain.pixel(130, 35), "справа от блока");

        // Буква в правом нижнем углу: много светлых точек, которых не было без
        // интерфейса, и есть промежуточные (край сглажен).
        let (mut white, mut soft) = (0, 0);
        for y in 150..260 {
            for x in 360..470 {
                let (a, b) = (img.pixel(x, y), plain.pixel(x, y));
                if a == b {
                    continue;
                }
                if a[0] > 245 && a[1] > 245 && a[2] > 245 {
                    white += 1;
                } else {
                    soft += 1;
                }
            }
        }
        assert!(white > 300, "светлых точек буквы {white}");
        assert!(soft > 20, "точек на краю буквы {soft}");
        // Второй слой — своей командой: блок 430..470 × 10..40.
        let top = img.pixel(450, 25);
        assert!(
            top[1] > 250 && top[0] < 5 && top[2] < 5,
            "блок второго слоя {top:?}"
        );
    }

    /// Прокрутка (И.8б): высокий блок внутри `Scroll` виден только в её окне, буквы и
    /// блок обрезаны ровно по краю.
    /// Окно 480×270 — четверть экрана 1920×1080.
    #[test]
    #[ignore = "нужен драйвер Vulkan"]
    fn game_ui_scroll_clips_its_content() {
        const SRC: &str = r#"
            screen Test {
                Scroll {
                    Rect().size(400, 800).background(#FF0000).radius(40)
                }
                .size(400, 200).anchor(top_left, margin: 40)
            }
        "#;
        let options = GpuOptions {
            validation: true,
            gpu: None,
        };
        let errors = validation_error_count();
        let plain = render_triangle_headless(&options, 480, 270).expect("кадр без интерфейса");
        tests::GAME_UI.set(Some(SRC));
        let img = render_triangle_headless(&options, 480, 270);
        tests::GAME_UI.set(None);
        let img = img.expect("кадр с интерфейсом");
        assert_eq!(validation_error_count(), errors, "ошибки проверки Vulkan");
        // Окно прокрутки 10..110 × 10..60: внутри красно, у нижнего края тоже (блок
        // идёт дальше, а не скругляется), ниже — кадр как без интерфейса.
        for (x, y) in [(60, 35), (60, 58), (12, 58)] {
            let p = img.pixel(x, y);
            assert!(p[0] > 250 && p[1] < 5 && p[2] < 5, "({x}, {y}) {p:?}");
        }
        for (x, y) in [(60, 62), (60, 120), (60, 200)] {
            assert_eq!(
                img.pixel(x, y),
                plain.pixel(x, y),
                "под прокруткой ({x}, {y})"
            );
        }
    }

    /// Поворот (И.11ж): длинная красная полоса с `.rotate(90)` стоит торчком посередине
    /// окна, а там, где она лежала бы без поворота, — кадр как без интерфейса.
    /// Окно 480×270 — четверть экрана 1920×1080.
    #[test]
    #[ignore = "нужен драйвер Vulkan"]
    fn game_ui_rotates_blocks() {
        const SRC: &str = r#"
            screen Test {
                Rect().size(800, 40).background(#FF0000).anchor(center).rotate(90)
            }
        "#;
        let options = GpuOptions {
            validation: true,
            gpu: None,
        };
        let errors = validation_error_count();
        let plain = render_triangle_headless(&options, 480, 270).expect("кадр без интерфейса");
        tests::GAME_UI.set(Some(SRC));
        let img = render_triangle_headless(&options, 480, 270);
        tests::GAME_UI.set(None);
        let img = img.expect("кадр с интерфейсом");
        assert_eq!(validation_error_count(), errors, "ошибки проверки Vulkan");
        // Полоса 10×200 пикселей окна: x 235..245, y 35..235.
        for (x, y) in [(240, 45), (240, 135), (240, 225)] {
            let p = img.pixel(x, y);
            assert!(p[0] > 250 && p[1] < 5 && p[2] < 5, "({x}, {y}) {p:?}");
        }
        for (x, y) in [(160, 135), (320, 135)] {
            assert_eq!(img.pixel(x, y), plain.pixel(x, y), "({x}, {y})");
        }
    }

    /// Оформление интерфейса (И.6а): градиент слева направо и цветная тень под блоком;
    /// картинка (И.6б).
    /// Окно 480×270 — четверть экрана 1920×1080.
    #[test]
    #[ignore = "нужен драйвер Vulkan"]
    fn game_ui_draws_gradient_and_shadow() {
        const SRC: &str = r#"
            screen Test {
                Rect().size(400, 120).background(gradient(#FF0000, #0000FF, 90))
                    .shadow(#00FF00, 16, y: 40).anchor(top_left, margin: 40)
                Rect().size(200, 120).background(image("test.png"))
                    .anchor(bottom_left, margin: 40)
            }
        "#;
        let options = GpuOptions {
            validation: true,
            gpu: None,
        };
        let errors = validation_error_count();
        let plain = render_triangle_headless(&options, 480, 270).expect("кадр без интерфейса");
        tests::GAME_UI.set(Some(SRC));
        let img = render_triangle_headless(&options, 480, 270);
        tests::GAME_UI.set(None);
        let img = img.expect("кадр с интерфейсом");
        assert_eq!(validation_error_count(), errors, "ошибки проверки Vulkan");

        // Блок: окно 10..110 × 10..40. Слева красный, справа синий, в середине поровну.
        let (left, mid, right) = (img.pixel(12, 25), img.pixel(60, 25), img.pixel(108, 25));
        assert!(left[0] > 240 && left[2] < 60, "левый край {left:?}");
        assert!(right[2] > 240 && right[0] < 60, "правый край {right:?}");
        assert!(
            mid[0] > 100 && mid[2] > 100 && mid[0].abs_diff(mid[2]) < 30,
            "середина {mid:?}"
        );
        // Тень: прямоугольник 10..110 × 20..50 с краем, размытым на 4 пикселя. Ниже блока
        // она зеленит кадр, сильнее у блока; дальше края размытия кадра не трогает.
        let near = img.pixel(60, 43);
        let soft = img.pixel(60, 51);
        let (pn, ps) = (plain.pixel(60, 43), plain.pixel(60, 51));
        assert!(
            near[1] > pn[1].saturating_add(80),
            "тень у блока {near:?}, было {pn:?}"
        );
        assert!(
            soft[1] > ps[1] && soft[1] < near[1],
            "мягкий край тени {soft:?}, было {ps:?}"
        );
        assert_eq!(img.pixel(60, 58), plain.pixel(60, 58), "за тенью");
        // Картинка (И.6б): окно 10..60 × 230..260, слева красная, справа синяя.
        let (l, r) = (img.pixel(14, 245), img.pixel(56, 245));
        assert!(l[0] > 230 && l[2] < 90, "левая половина картинки {l:?}");
        assert!(r[2] > 230 && r[0] < 90, "правая половина картинки {r:?}");
        assert_eq!(
            img.pixel(70, 245),
            plain.pixel(70, 245),
            "справа от картинки"
        );
    }

    /// Живые фоны (И.6г): программа из файла игры собирается на лету и рисует блок;
    /// фон меню песочницы собирается и греет низ; сломанная программа не роняет кадр.
    /// Окно 480×270 — четверть экрана 1920×1080.
    #[test]
    #[ignore = "нужен драйвер Vulkan"]
    fn game_ui_draws_live_backgrounds() {
        const SRC: &str = r#"
            screen Test {
                Rect().size(200, 120).background(shader("test_fx.slang"))
                    .anchor(top_left, margin: 40)
                Rect().size(400, 200).background(shader("fx/sparks.slang"))
                    .anchor(bottom_right, margin: 40)
                Rect().size(200, 120).background(shader("bad.slang"))
                    .anchor(bottom_left, margin: 40)
                Rect().size(100, 60).background(video("test.webm"))
                    .anchor(top, margin: 40)
            }
        "#;
        let options = GpuOptions {
            validation: true,
            gpu: None,
        };
        let errors = validation_error_count();
        let plain = render_triangle_headless(&options, 480, 270).expect("кадр без интерфейса");
        tests::GAME_UI.set(Some(SRC));
        let img = render_triangle_headless(&options, 480, 270);
        tests::GAME_UI.set(None);
        let img = img.expect("кадр с интерфейсом");
        assert_eq!(validation_error_count(), errors, "ошибки проверки Vulkan");

        // Простой фон: окно 10..60 × 10..40, слева красный, справа синий.
        let (l, r) = (img.pixel(12, 25), img.pixel(58, 25));
        assert!(l[0] > 230 && l[2] < 100, "левый край фона {l:?}");
        assert!(r[2] > 230 && r[0] < 100, "правый край фона {r:?}");
        // Фон меню: окно 370..470 × 210..260, внизу жар — красного больше синего.
        let warm = img.pixel(420, 258);
        assert_ne!(warm, plain.pixel(420, 258), "фон меню нарисован");
        assert!(warm[0] > warm[2] + 20, "жар внизу {warm:?}");
        // Сломанная программа: блок пустой, кадр как без интерфейса.
        assert_eq!(img.pixel(35, 245), plain.pixel(35, 245), "сломанный фон");
        // Ролик (Вд.2б): кадр залит в текстуру потока командами кадра — окно 227..253 × 10..25.
        let v = img.pixel(240, 17);
        assert!(v[0] > 230 && v[1] < 30 && v[2] > 230, "кадр ролика {v:?}");
    }

    /// Экран интерфейса в мире (И.7): экран .rui рисуется в свою картинку, и сцена «3D»
    /// кладёт её на `Screen`: верх красный, низ синий — картинка не перевёрнута. Без
    /// экрана интерфейса там тёмная заглушка.
    #[test]
    #[ignore = "нужен драйвер Vulkan"]
    fn world_screen_shows_its_ui() {
        const SCENE: &str = r#"(
    format: "reyvec-space",
    version: 1,
    camera: Some((eye: (0.0, 1.0, 3.0), look_at: (0.0, 1.0, 0.0))),
    materials: [(name: "пол", color: (0.18, 0.19, 0.21), grid: true)],
    lamps: [(at: (1.5, 2.5, 2.0), color: (1.0, 1.0, 1.0), power: 6.0, range: 8.0)],
    objects: [(name: "пол", material: "пол", shape: Plane(normal: (0.0, 1.0, 0.0), offset: 0.0))],
    meshes: [(name: "табло", mesh: Screen(ui: "board", size: (2.0, 1.0), pixels: (256, 128)),
        at: (0.0, 1.0, 0.0))],
)"#;
        const UI: &str = r#"screen Board {
            Column {
                Rect().size(100%, 50%).background(#FF0000)
                Rect().size(100%, 50%).background(#0000FF)
            }.size(100%, 100%)
        }"#;
        let options = GpuOptions {
            validation: true,
            gpu: None,
        };
        let errors = validation_error_count();
        let scene = HeadlessScene {
            width: 320,
            height: 240,
            time: 0.0,
            shader_error: false,
            scene: DemoScene::Space,
            msaa: Msaa::Off,
            perceptual_edges: false,
            fill: crate::FillMode::default(),
            zoom: false,
            files: crate::UserFiles {
                space: Some(SCENE.into()),
                ..Default::default()
            },
        };
        let dark = render_headless(&options, &scene).expect("кадр с заглушкой");
        tests::WORLD_UI.set(Some(("board", UI, [256, 128])));
        let lit = render_headless(&options, &scene);
        tests::WORLD_UI.set(None);
        let lit = lit.expect("кадр с экраном");
        assert_eq!(validation_error_count(), errors, "ошибки проверки Vulkan");
        // Табло 2×1 м в 3 м от камеры — середина кадра. Верх и низ табло.
        let (top, bottom) = (lit.pixel(160, 100), lit.pixel(160, 140));
        let (dt, db) = (dark.pixel(160, 100), dark.pixel(160, 140));
        assert!(top[0] > top[2] + 80, "верх красный {top:?}");
        assert!(bottom[2] > bottom[0] + 80, "низ синий {bottom:?}");
        assert!(
            top[0] > dt[0].saturating_add(80) && bottom[2] > db[2].saturating_add(80),
            "с экраном ярче заглушки: {top:?} {bottom:?}, было {dt:?} {db:?}"
        );
    }

    #[test]
    #[ignore = "нужен драйвер Vulkan"]
    fn triangle_is_drawn() {
        let options = GpuOptions {
            validation: true,
            gpu: None,
        };
        let img = render_triangle_headless(&options, 128, 64).expect("рисование без окна");
        eprintln!("Нарисовано на: {}", img.adapter);

        // Угол: фон. Картинка в sRGB, как окно: видеокарта перевела линейный цвет в sRGB.
        let corner = img.pixel(0, 0);
        let srgb = |c: f32| {
            if c <= 0.003_130_8 {
                c * 12.92
            } else {
                1.055 * c.powf(1.0 / 2.4) - 0.055
            }
        };
        let [r, g, b, a] = crate::CLEAR_COLOR;
        let expect_bg = [srgb(r), srgb(g), srgb(b), a].map(|c| (c * 255.0).round() as u8);
        for ch in 0..4 {
            assert!(
                corner[ch].abs_diff(expect_bg[ch]) <= 1,
                "угол {corner:?}, ожидали фон {expect_bg:?}"
            );
        }

        // Центр: внутри треугольника, смесь трёх цветов, заметно ярче фона.
        let center = img.pixel(64, 32);
        assert!(
            center[0] > 60 && center[1] > 60 && center[2] > 60,
            "центр {center:?}"
        );

        // Верхняя вершина красная: точка чуть ниже неё заметно краснее остальных каналов.
        // Y вверх: вершина (0, 0.6) в NDC оказывается в верхней части картинки.
        let near_top = img.pixel(64, 17);
        assert!(
            near_top[0] > near_top[1] && near_top[0] > near_top[2],
            "у верхней вершины {near_top:?}"
        );

        // Слева: шахматка из текстуры (центр приходится на светлую клетку).
        // Её цвет хранится в sRGB, видеокарта переводит его в линейный при чтении.
        let checker = img.pixel(27, 32);
        assert!(
            checker[0] > 180 && checker[1] > 170 && checker[2] > 200,
            "шахматка {checker:?}"
        );
        // Справа: круг с оранжевым оттенком.
        let disk = img.pixel(101, 32);
        assert!(
            disk[0] > 220 && disk[1] > 180 && disk[2] < 160,
            "круг {disk:?}"
        );

        // Замеры проходов: на lavapipe метки времени есть, проходы графа по порядку.
        let t = img.gpu_timings.as_ref().expect("замеры видеокарты");
        eprintln!("Видеокарта на кадр: {}", t.describe());
        let names: Vec<_> = t.passes.iter().map(|p| p.name).collect();
        assert_eq!(names.last(), Some(&"чтение"), "проходы {names:?}");
        assert!(t.passes.iter().all(|p| p.ms >= 0.0));
        let sum: f64 = t.passes.iter().map(|p| p.ms).sum();
        assert!(
            (sum - t.total_ms).abs() < 1e-6,
            "сумма {sum} и всего {}",
            t.total_ms
        );

        assert_eq!(validation_error_count(), 0, "ошибки валидации Vulkan");
    }
}
