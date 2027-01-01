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
use crate::{AdapterInfo, GpuError, LabKnobs, VkResultExt};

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
    /// Поле уровня 2.5D-вида (7.18в).
    pub level_field: crate::LevelFieldStatus,
    /// Сколько образцов MSAA умеют полигоны на этой видеокарте (биты `1, 2, 4, 8…`, как
    /// у Vulkan; 7.18е2). Только у кадра с испытательными ручками, иначе 0.
    pub mesh_samples: u32,
    /// Перед снимаемым кадром ещё были загрузки на видеокарту (только с ручками).
    pub uploads: bool,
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
    render_headless_with(options, scene, play, game, None)
}

/// Как [`render_headless_play`], но с испытательными ручками `lab` (Ар.5а): так проверки
/// графики из `reyvec-gpu-lab` включают опыты и замеры, которых обычный кадр не трогает.
pub fn render_headless_lab(
    options: &GpuOptions,
    scene: &HeadlessScene,
    play: Option<&HeadlessPlay>,
    game: &mut dyn crate::GamePort,
    lab: &LabKnobs<'_>,
) -> Result<HeadlessImage, GpuError> {
    render_headless_with(options, scene, play, game, Some(lab))
}

fn render_headless_with(
    options: &GpuOptions,
    scene: &HeadlessScene,
    play: Option<&HeadlessPlay>,
    game: &mut dyn crate::GamePort,
    lab: Option<&LabKnobs<'_>>,
) -> Result<HeadlessImage, GpuError> {
    let core = Core::new(options.validation, None)?;
    let ctx = GpuContext::new(core, options, None).map_err(|failed| failed.0)?;
    let frame = render(&ctx, scene, play, game, lab)?;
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
        level_field: frame.level_field,
        mesh_samples: frame.mesh_samples,
        uploads: frame.uploads,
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
    level_field: crate::LevelFieldStatus,
    mesh_samples: u32,
    uploads: bool,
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

/// Мир к кадру без окна: здесь хозяин — сама проверка, она и спрашивает игру (как
/// программа перед [`crate::WindowRenderer::render`]).
fn world_for(
    demo: &mut Demo,
    game: &mut dyn crate::GamePort,
    scene: DemoScene,
    time: f32,
    aspect: f32,
) -> crate::WorldFeed {
    let ask = demo.world_ask(scene, time, aspect);
    let mut feed = game.world(&ask, demo.shapes_mut());
    // Земля треугольниками (Тр.3б): куски строятся в фоне, а снимок — один кадр. Ждём
    // первый набор (не дольше трёх минут), чтобы снимок был с треугольниками.
    let started = std::time::Instant::now();
    while demo.terrain_triangles()
        && feed
            .space
            .as_ref()
            .is_some_and(|s| s.frame.terrain.is_some() && s.terrain_pieces.is_none())
        && started.elapsed() < std::time::Duration::from_secs(180)
    {
        std::thread::sleep(std::time::Duration::from_millis(20));
        feed = game.world(&ask, demo.shapes_mut());
    }
    feed
}

fn render(
    ctx: &GpuContext,
    scene: &HeadlessScene,
    play: Option<&HeadlessPlay>,
    game: &mut dyn crate::GamePort,
    lab: Option<&LabKnobs<'_>>,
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
    let aspect = width as f32 / height.max(1) as f32;
    let mut space_after: Option<reyvec_space::SpaceScene> = None;
    let (mut mesh_samples, mut uploads) = (0, false);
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
            game.space_load(text, dir);
            // Правка уровня в редакторе (перенос предмета): кадры до снимаемого рисуют
            // прежний файл, снимаемый — новый.
            if let Some(before) = lab.and_then(|k| k.space_before) {
                space_after = game.space_set(before.clone());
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
            // Эталоны — в полном разрешении 3D на любой видеокарте; тесты 7.14 уменьшают.
            demo.set_space_scale(crate::SpaceScale::Full);
            demo.set_level_render(crate::LevelRender::Sdf);
            if let Some(k) = lab {
                // Тесты поля сравнивают кадры с полем и без него и с «углами из поля» и без них.
                demo.set_space_field(!k.field_off);
                demo.set_space_ao_field(k.ao_from_field);
                demo.set_space_scale(k.space_scale);
                demo.set_space_fsr1(k.space_fsr1);
                demo.set_space_rcas(k.space_rcas);
                demo.set_level_view(k.level_view);
                demo.set_level_render(k.level_render);
                // Нормаль по всей сцене, как до 7.18д5 (для сравнения).
                demo.set_full_normal(k.full_normal);
                // Без карт теней ламп (7.18е): где они затеняют.
                demo.set_no_shadow_maps(k.no_shadow_maps);
                // Ближняя проба углов по формам и треугольниками (8.20г).
                demo.set_exact_near_ao(k.exact_near_ao);
                // Полигоны без образцов MSAA (7.18е2): края призм как до него.
                demo.set_no_mesh_msaa(k.no_mesh_msaa);
                // Кадр «3D» через картинку сцены, как до 7.20а (для сравнения).
                demo.set_no_direct(k.no_direct);
                mesh_samples = demo.mesh_counts().as_raw();
                // Шаг в пустоте не длиннее клетки, как до 7.18д4 (для сравнения).
                demo.set_space_free(!k.free_off);
                // Сетка отсева по шарам, как до 8.8а (для сравнения).
                demo.set_space_boxes(!k.sphere_grid);
                // Предметы только по шару, как до М.1в (для сравнения).
                demo.set_space_object_boxes(!k.spheres_only);
                // Поле уровня в общем переборе, как до 7.18д3 (для сравнения).
                demo.set_level_field_apart(!k.level_field_in_loop);
                // Счётчики лучей (7.18д2).
                demo.set_space_counters(ctx, gpu, &ShaderLibrary::new(false), k.space_counters)?;
            }
            if let Some(render) = play.and_then(|p| p.level) {
                demo.set_level_view(true);
                demo.set_level_render(render);
            }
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
            if let Some(k) = lab {
                if k.level_warm {
                    let world = world_for(demo, game, scene.scene, scene.time, aspect);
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
                demo.set_level_edit(k.level_edit);
            }
        }
        // Интерфейс игры поверх кадра (И.1): слои готовит проверка.
        if let Some(k) = lab
            && !k.game_ui.is_empty()
        {
            let gpu = r.gpu.as_mut().expect("ресурсы созданы выше");
            let mut ui = crate::game_ui::GameUiRenderer::new(
                ctx,
                gpu,
                &ShaderLibrary::new(false),
                FORMAT,
                1,
            )?;
            ui.set(ctx, gpu, k.game_ui)?;
            r.game_ui = Some(ui);
        }
        // Экран интерфейса в мире (И.7): рисуется в свою картинку, 3D кладёт её на экран.
        if let Some(k) = lab
            && !k.world_ui.is_empty()
        {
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
            ui.set_world(ctx, gpu, k.world_ui)?;
            if let Some(demo) = r.demo.as_mut() {
                demo.set_world_screens(ui.world_textures());
            }
        }
        // Проверка на чтение незаполненной памяти (8.0).
        if let Some(k) = lab {
            r.transients.set_poison(k.poison, k.poison_only);
        }
        // Замер краёв по частям (8.1).
        if let (Some(k), Some(demo)) = (lab, r.demo.as_mut()) {
            demo.set_edge_probe(k.edge_probe);
            demo.set_edge_creases(k.edge_creases);
            demo.set_edge_shadow_reuse(k.edge_shadow_reuse);
            demo.set_edge_far_meters(k.edge_far);
            demo.set_post_aa(k.post_aa);
            demo.set_space_triangles(k.triangles);
            if k.triangles {
                // Сцену держит игра (Ар.5в): её общее — до первого кадра.
                if let Some(look) = game.space_look() {
                    demo.take_space_look(&look);
                }
                demo.wait_space_meshes();
            }
            demo.set_plane_shadows(k.plane_shadows);
            demo.set_model_shadow_maps(k.model_shadow_maps);
            demo.set_model_rt_shadows(k.model_rt_shadows);
            demo.set_terrain_triangles(k.terrain_triangles);
            demo.set_models_per_frame(k.models_per_frame);
            demo.set_model_clusters(k.model_clusters);
            // Тестовые сцены маленькие: кусочки в них проверяются всегда, а не по порогу.
            demo.set_model_clusters_auto(false);
            demo.set_model_occlusion(k.model_occlusion);
            demo.set_space_rt(k.space_rt);
            demo.set_sun_cache(k.sun_cache);
            demo.set_sun_cache_one_frame();
            demo.set_shadow_reuse(k.shadow_reuse);
            demo.set_reflections(k.reflections);
            // Тесты 3D сверяют кадры пиксель в пиксель, а ореол разносит любое отличие
            // по соседям: в 3D свечение включает только свой тест.
            if scene.scene == DemoScene::Space {
                demo.set_glow(k.glow);
            }
            demo.set_glossy(k.glossy);
            demo.set_path_ref(k.path_frames > 0);
            demo.set_path_bounces(k.path_bounces);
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
        let pre_frames = lab.map_or(0, |k| {
            if k.space_before.is_some() {
                2
            } else if k.shadow_reuse || k.warm_scene.is_some() {
                1
            } else {
                k.path_frames.max(k.frames).saturating_sub(1)
            }
        });
        for _ in 0..pre_frames {
            let k = lab.expect("кадры до снимаемого — только с ручками");
            d.begin_command_buffer(
                cmd,
                &vk::CommandBufferBeginInfo::default()
                    .flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT),
            )
            .ctx("запись команд")?;
            let gpu = r.gpu.as_mut().expect("ресурсы созданы выше");
            let demo = r.demo.as_mut().expect("сцена создана выше");
            let (time, warm) = (
                scene.time - if k.shadow_reuse { 0.05 } else { 0.0 },
                k.warm_scene.unwrap_or(scene.scene),
            );
            let world = world_for(demo, game, warm, time, aspect);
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
        if let Some(space) = space_after.take() {
            game.space_set(space);
        }
        d.begin_command_buffer(
            cmd,
            &vk::CommandBufferBeginInfo::default()
                .flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT),
        )
        .ctx("запись команд")?;
        let gpu = r.gpu.as_mut().expect("ресурсы созданы выше");
        let demo = r.demo.as_mut().expect("сцена создана выше");
        let world = world_for(demo, game, scene.scene, scene.time, aspect);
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
        if lab.is_some() {
            uploads = demo.has_uploads();
        }
        let camera = demo.camera_view();
        let player = demo.file_player();
        // Сломанный или оборванный скрипт сцены меняет кадр (монетки замирают): тест
        // должен упасть с понятной причиной, а не с разницей точек.
        if let (Some(_), Some(info)) = (lab, demo.script_info()) {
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
            level_field,
            mesh_samples,
            uploads,
        })
    }
}
