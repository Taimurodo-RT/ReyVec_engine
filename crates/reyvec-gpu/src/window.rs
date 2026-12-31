//! Вывод кадров в окно: поверхность, swapchain, синхронизация кадров.

use std::sync::Arc;

use ash::{khr, vk};
use raw_window_handle::{HasDisplayHandle, HasWindowHandle};

use crate::context::{Core, GpuContext, GpuOptions};
use crate::demo::{Demo, DemoScene, Msaa};
use crate::game_ui::GameUiRenderer;
use crate::graph::{Access, GraphReport, ImageHandle, ImageState, RenderGraph, TransientPool};
use crate::headless::FrameImage;
use crate::pipeline::color_range;
use crate::resources::{BufferId, BufferMemory, GpuResources};
use crate::shaders::ShaderLibrary;
use crate::timing::{GpuFrameTimings, GpuTimer};
use crate::ui::{UiFrame, UiRenderer};
use crate::{AdapterInfo, GpuError, VkResultExt};

/// Сколько кадров видеокарта может готовить одновременно с процессором.
const FRAMES_IN_FLIGHT: usize = 2;

/// Окно, в которое умеет рисовать [`WindowRenderer`]. Подходит, например, `winit::window::Window`.
pub trait WindowTarget: HasWindowHandle + HasDisplayHandle + Send + Sync {}
impl<T: HasWindowHandle + HasDisplayHandle + Send + Sync> WindowTarget for T {}

/// Настройки вывода в окно.
#[derive(Clone, Debug)]
pub struct RendererOptions {
    /// Общие настройки GPU.
    pub gpu: GpuOptions,
    /// Вертикальная синхронизация: кадров не больше частоты монитора, без разрывов.
    pub vsync: bool,
    /// Следить за файлами шейдеров и перезагружать их на лету.
    pub hot_reload: bool,
    /// Свои файлы для сцен «SVG» и «Motif»; без них там примеры.
    pub files: crate::UserFiles,
}

/// Что произошло с кадром.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrameStatus {
    /// Кадр нарисован и отправлен на экран.
    Presented,
    /// Кадр пропущен: окно свёрнуто или swapchain пересоздаётся.
    Skipped,
}

/// Если старый swapchain так долго не удаётся удалить (забор показа не сработал),
/// останавливаем видеокарту и удаляем его наверняка.
const RETIRE_TIMEOUT_FRAMES: u64 = 120;

/// Старый swapchain после изменения размера окна. Его последние кадры могут ещё
/// показываться, поэтому он удаляется не сразу, а когда сработают заборы всех его показов.
struct Retired {
    swapchain: vk::SwapchainKHR,
    views: Vec<vk::ImageView>,
    semaphores: Vec<vk::Semaphore>,
    /// Номер кадра, когда swapchain стал старым.
    frame: u64,
}

/// Заборы показа (VK_EXT_swapchain_maintenance1): забор срабатывает, когда показ кадра
/// закончил пользоваться картинкой и семафором. Только по ним можно точно сказать,
/// что старый swapchain больше не нужен.
#[derive(Default)]
struct PresentFences {
    /// Показы в работе: в какой swapchain и какой забор.
    pending: Vec<(vk::SwapchainKHR, vk::Fence)>,
    free: Vec<vk::Fence>,
}

impl PresentFences {
    fn take(&mut self, device: &ash::Device) -> Result<vk::Fence, GpuError> {
        if let Some(f) = self.free.pop() {
            return Ok(f);
        }
        // SAFETY: простой объект устройства, уничтожается в destroy().
        unsafe { device.create_fence(&vk::FenceCreateInfo::default(), None) }.ctx("забор показа")
    }

    /// Возвращает в оборот заборы показов, которые уже закончились.
    fn collect(&mut self, device: &ash::Device) -> Result<(), GpuError> {
        let mut i = 0;
        while i < self.pending.len() {
            let fence = self.pending[i].1;
            // SAFETY: забор принадлежит этому устройству.
            if unsafe { device.get_fence_status(fence) }.ctx("состояние забора показа")?
            {
                // SAFETY: забор сработал, его больше никто не ждёт.
                unsafe { device.reset_fences(&[fence]) }.ctx("сброс забора показа")?;
                self.free.push(fence);
                self.pending.swap_remove(i);
            } else {
                i += 1;
            }
        }
        Ok(())
    }

    /// Есть ли незаконченные показы в `swapchain`.
    fn busy(&self, swapchain: vk::SwapchainKHR) -> bool {
        self.pending.iter().any(|(s, _)| *s == swapchain)
    }

    /// Уничтожает все заборы. Вызывать, когда видеокарта простаивает.
    fn destroy(&mut self, device: &ash::Device) {
        for f in self
            .free
            .drain(..)
            .chain(self.pending.drain(..).map(|(_, f)| f))
        {
            // SAFETY: видеокарта простаивает (условие функции).
            unsafe { device.destroy_fence(f, None) };
        }
    }
}

/// Снимок кадра, записанный в команды кадра и ждущий, пока видеокарта его закончит.
struct PendingSnapshot {
    /// Ячейка кадра в работе: снимок готов, когда дождались её забора.
    slot: usize,
    buffer: BufferId,
    width: u32,
    height: u32,
    /// Картинка окна в порядке BGRA (переставляем в RGBA при чтении).
    bgra: bool,
}

struct FrameSync {
    pool: vk::CommandPool,
    cmd: vk::CommandBuffer,
    image_available: vk::Semaphore,
    in_flight: vk::Fence,
}

/// Рисует кадры в окно.
///
/// Владеет окном (через `Arc`), поэтому поверхность Vulkan не переживёт окно.
pub struct WindowRenderer {
    frames: Vec<FrameSync>,
    frame_index: usize,
    /// Один семафор на каждое изображение swapchain: им ждёт показ кадра.
    render_finished: Vec<vk::Semaphore>,
    images: Vec<vk::Image>,
    views: Vec<vk::ImageView>,
    swapchain: vk::SwapchainKHR,
    format: vk::SurfaceFormatKHR,
    extent: vk::Extent2D,
    present_mode: vk::PresentModeKHR,
    vsync: bool,
    needs_recreate: bool,
    resources: Option<GpuResources>,
    demo: Option<Demo>,
    /// Свои файлы для сцен «SVG» и «Motif».
    files: crate::UserFiles,
    /// Какую сцену песочницы рисовать.
    scene: DemoScene,
    /// Какое сглаживание просили (видеокарта может уметь меньше).
    msaa_wanted: Msaa,
    /// Как рисовать кадр: переключатели панели и опытов (Д.4а). Кадр применяет их сам.
    settings: crate::RenderSettings,
    /// Что из настроек кадр уже применил (`None` — ещё ничего, применить всё).
    applied: Option<crate::RenderSettings>,
    /// Просили ли компактный кадр сцены (видеокарта может не уметь).
    compact_scene_wanted: bool,
    ui: Option<UiRenderer>,
    /// Интерфейс игры из `reyvec-ui` (проход «интерфейс», решение 0022).
    game_ui: Option<GameUiRenderer>,
    /// Изменения текстур панели, ещё не попавшие на видеокарту. Копятся, пока кадры
    /// пропускаются (окно свёрнуто): иначе, например, атлас шрифта потерялся бы.
    ui_textures: egui::TexturesDelta,
    shaders: ShaderLibrary,
    /// Временные картинки графа кадра.
    transients: TransientPool,
    retired: Vec<Retired>,
    present_fences: PresentFences,
    /// Замер времени проходов на видеокарте (нет, если видеокарта не умеет).
    timer: Option<GpuTimer>,
    /// Картинки окна можно копировать (нужно для снимков кадра).
    snapshot_supported: bool,
    /// Можно ли копировать в картинки окна (нужно окну просмотра, [`Self::set_view_rect`]).
    copy_to_window: bool,
    /// Окно просмотра: кадр сцены рисуется только в этом прямоугольнике окна (x, y,
    /// ширина, высота в пикселях), остальное окно — фон под панели.
    view_rect: Option<[u32; 4]>,
    /// Ровный фон окна просмотра вместо кадра сцены (линейный цвет), см.
    /// [`Self::set_scene_backdrop`].
    backdrop: Option<[f32; 4]>,
    snapshot_requested: bool,
    /// Запись ролика (Рл.1): снимок каждого кадра.
    recording: bool,
    /// Снимки в работе: не больше одного на ячейку кадра.
    snapshot_pending: Vec<PendingSnapshot>,
    /// Готовые снимки по порядку кадров.
    snapshot_ready: std::collections::VecDeque<FrameImage>,
    /// Устройство графа последнего кадра (в лог пишется, когда оно меняется).
    last_graph: Option<GraphReport>,
    /// Сквозной номер кадра, нужен очереди отложенного удаления.
    frame_number: u64,
    swapchain_loader: khr::swapchain::Device,
    surface_loader: khr::surface::Instance,
    surface: vk::SurfaceKHR,
    // Порядок важен: сначала устройство и экземпляр, потом окно.
    ctx: GpuContext,
    _window: Arc<dyn WindowTarget>,
}

impl WindowRenderer {
    /// Создаёт Vulkan, выбирает видеокарту и готовит вывод в окно размера `size` (в пикселях).
    /// Файлы сцен из `options` программа сразу отдаёт игре ([`Self::files`]): графика
    /// игру не видит (шаг Д.7в).
    pub fn new(
        window: Arc<dyn WindowTarget>,
        size: [u32; 2],
        options: &RendererOptions,
    ) -> Result<Self, GpuError> {
        let display = window
            .display_handle()
            .map_err(|e| GpuError::Window(e.to_string()))?
            .as_raw();
        let window_handle = window
            .window_handle()
            .map_err(|e| GpuError::Window(e.to_string()))?
            .as_raw();

        let started = std::time::Instant::now();
        let core = Core::new(options.gpu.validation, Some(display))?;
        let surface_loader = khr::surface::Instance::new(&core.entry, &core.instance);
        // SAFETY: дескрипторы окна действительны, окно живёт дольше поверхности
        // (WindowRenderer держит Arc на окно и уничтожает поверхность первым).
        let surface = unsafe {
            ash_window::create_surface(&core.entry, &core.instance, display, window_handle, None)
        }
        .ctx("поверхность окна")?;

        let ctx = match GpuContext::new(core, &options.gpu, Some((&surface_loader, surface))) {
            Ok(ctx) => ctx,
            Err(failed) => {
                let (e, core) = *failed;
                // Поверхность принадлежит экземпляру: убираем её до того, как уйдёт core.
                // SAFETY: поверхность ещё ни для чего не использовалась.
                unsafe { surface_loader.destroy_surface(surface, None) };
                drop(core);
                return Err(e);
            }
        };
        let swapchain_loader = khr::swapchain::Device::new(ctx.instance(), &ctx.device);

        let mut renderer = Self {
            frames: Vec::new(),
            frame_index: 0,
            render_finished: Vec::new(),
            images: Vec::new(),
            views: Vec::new(),
            swapchain: vk::SwapchainKHR::null(),
            format: vk::SurfaceFormatKHR::default(),
            extent: vk::Extent2D::default(),
            present_mode: vk::PresentModeKHR::FIFO,
            vsync: options.vsync,
            needs_recreate: true,
            resources: None,
            demo: None,
            files: options.files.clone(),
            scene: DemoScene::default(),
            msaa_wanted: Msaa::for_adapter(ctx.adapter.kind),
            settings: crate::RenderSettings::for_adapter(ctx.adapter.kind),
            applied: None,
            compact_scene_wanted: true,
            ui: None,
            game_ui: None,
            ui_textures: egui::TexturesDelta::default(),
            shaders: ShaderLibrary::new(options.hot_reload),
            transients: TransientPool::new(),
            retired: Vec::new(),
            present_fences: PresentFences::default(),
            timer: None,
            snapshot_supported: false,
            copy_to_window: false,
            view_rect: None,
            backdrop: None,
            snapshot_requested: false,
            recording: false,
            snapshot_pending: Vec::new(),
            snapshot_ready: std::collections::VecDeque::new(),
            last_graph: None,
            frame_number: 0,
            swapchain_loader,
            surface_loader,
            surface,
            ctx,
            _window: window,
        };
        // Дальше при любой ошибке Drop аккуратно уберёт всё созданное.
        renderer.create_frames()?;
        renderer.resources = Some(GpuResources::new(&renderer.ctx)?);
        renderer.timer = GpuTimer::new(&renderer.ctx, FRAMES_IN_FLIGHT)?;
        renderer.recreate_swapchain(size)?;
        tracing::info!(
            "Вывод в окно: {}×{}, формат {:?}, режим показа {:?}",
            renderer.extent.width,
            renderer.extent.height,
            renderer.format.format,
            renderer.present_mode
        );
        if renderer.ctx.present_fences {
            tracing::info!(
                "Заборы показа есть (VK_EXT_swapchain_maintenance1): при изменении размера окна видеокарта не останавливается"
            );
        } else {
            tracing::info!(
                "Заборов показа нет: при изменении размера окна видеокарта на миг останавливается"
            );
        }
        let (built, build_ms, slowest_ms) = crate::pipeline::build_stats();
        tracing::info!(
            "Подготовка видеокарты: {:.1} с, из них сборка конвейеров шейдеров {built} шт. за \
             {:.1} с (самая долгая {slowest_ms:.0} мс). Долго только первый раз после \
             обновления — видеодрайвер переводил новые шейдеры; долго каждый раз — его кэш \
             шейдеров не работает",
            started.elapsed().as_secs_f64(),
            build_ms / 1000.0
        );
        Ok(renderer)
    }

    /// Видеокарта, на которой идёт рисование.
    pub fn adapter(&self) -> &AdapterInfo {
        &self.ctx.adapter
    }

    /// Желаемые настройки кадра (что просили; что видеокарта на деле делает, отвечают
    /// отдельные функции, например [`Self::space_rt`]).
    pub fn settings(&self) -> &crate::RenderSettings {
        &self.settings
    }

    /// Настройки кадра для правки: поменянное применится в начале следующего кадра.
    pub fn settings_mut(&mut self) -> &mut crate::RenderSettings {
        &mut self.settings
    }

    /// Какая сцена песочницы рисуется.
    pub fn scene(&self) -> DemoScene {
        self.scene
    }

    /// Переключает сцену песочницы со следующего кадра.
    pub fn set_scene(&mut self, scene: DemoScene) {
        if scene != self.scene {
            tracing::info!("Сцена: {}", scene.title());
        }
        self.scene = scene;
    }

    /// Сглаживание, с которым сейчас рисуется сцена.
    pub fn msaa(&self) -> Msaa {
        self.demo.as_ref().map_or(Msaa::Off, Demo::msaa)
    }

    /// Края при MSAA сводятся «как в редакторах» (в цвете экрана), а не физически точно.
    pub fn perceptual_edges(&self) -> bool {
        self.demo.as_ref().is_none_or(Demo::perceptual_edges)
    }

    /// Как рисуются залитые векторные фигуры.
    pub fn fill(&self) -> crate::FillMode {
        self.demo.as_ref().map_or_else(Default::default, Demo::fill)
    }

    /// Включена ли лупа векторной сцены.
    pub fn zoom(&self) -> bool {
        self.demo.as_ref().is_some_and(Demo::zoom)
    }

    /// Камера векторных сцен (сдвиг и приближение).
    pub fn camera(&self) -> reyvec_vector::Camera2D {
        self.demo.as_ref().map(Demo::camera).unwrap_or_default()
    }

    /// Ставит камеру векторных сцен со следующего кадра.
    pub fn set_camera(&mut self, camera: reyvec_vector::Camera2D) {
        if let Some(demo) = self.demo.as_mut() {
            demo.set_camera(camera);
        }
    }

    /// Камера сцены «3D» (7.1).
    pub fn space_camera(&self) -> reyvec_sdf::Camera3D {
        self.demo
            .as_ref()
            .map(Demo::space_camera)
            .unwrap_or_default()
    }

    /// Камера сцены «3D» по R: из файла сцены или вид по умолчанию.
    pub fn space_home_camera(&self) -> reyvec_sdf::Camera3D {
        self.demo
            .as_ref()
            .map_or_else(reyvec_sdf::Camera3D::default, Demo::space_home_camera)
    }

    /// Ставит камеру сцены «3D» со следующего кадра.
    pub fn set_space_camera(&mut self, camera: reyvec_sdf::Camera3D) {
        if let Some(demo) = self.demo.as_mut() {
            demo.set_space_camera(camera);
        }
    }

    /// Время процессора на векторный кадр (сцена и движок раздельно), число фигур и
    /// сколько из них нарисовано после отсечения. `None` у сцены без векторов.
    pub fn vector_cpu(&self) -> Option<crate::VectorCpu> {
        self.demo
            .as_ref()
            .map(Demo::vector_cpu)
            .filter(|c| c.shapes > 0)
    }

    /// Линии фона сцены «свет» берутся из картинки поля расстояний.
    pub fn light_field(&self) -> bool {
        self.demo.as_ref().is_some_and(Demo::light_field)
    }

    /// Свечение и мягкий переход к белому в сцене «лампы и тени» (4.4).
    pub fn glow(&self) -> bool {
        self.demo.as_ref().is_some_and(Demo::glow)
    }

    /// Лёгкий шум при выводе против полос на плавных переходах (4.4).
    pub fn dither(&self) -> bool {
        self.demo.as_ref().is_some_and(Demo::dither)
    }

    /// Лупа векторной сцены (увеличение в 8 раз у края сердца) со следующего кадра.
    pub fn set_zoom(&mut self, on: bool) {
        if let Some(demo) = self.demo.as_mut() {
            demo.set_zoom(on);
        }
    }

    /// Что получится, если попросить сглаживание `msaa` (видеокарта может уметь меньше).
    pub fn msaa_supported(&self, msaa: Msaa) -> Msaa {
        self.demo
            .as_ref()
            .map_or(Msaa::Off, |d| d.msaa_supported(msaa))
    }

    /// Сглаживание по умолчанию для этой видеокарты: 2× на встроенной, 4× на остальных.
    pub fn msaa_default(&self) -> Msaa {
        Msaa::for_adapter(self.ctx.adapter.kind)
    }

    /// Просит сглаживание со следующего кадра. Если видеокарта не умеет столько точек на
    /// пиксель, берётся ближайшее меньшее. Смена сглаживания на миг останавливает видеокарту.
    pub fn set_msaa(&mut self, msaa: Msaa) {
        self.msaa_wanted = msaa;
    }

    /// Рисуется ли сцена в компактный кадр (4 байта на точку) вместо точного (8 байт).
    pub fn compact_scene(&self) -> bool {
        self.demo.as_ref().is_some_and(Demo::compact_scene)
    }

    /// Умеет ли видеокарта компактный кадр сцены.
    pub fn compact_scene_supported(&self) -> bool {
        self.demo
            .as_ref()
            .is_some_and(Demo::compact_scene_supported)
    }

    /// Просит компактный или точный кадр сцены со следующего кадра. Смена на миг
    /// останавливает видеокарту.
    pub fn set_compact_scene(&mut self, compact: bool) {
        self.compact_scene_wanted = compact;
    }

    /// Режим показа кадров словами: с вертикальной синхронизацией или без.
    pub fn present_mode_name(&self) -> &'static str {
        match self.present_mode {
            vk::PresentModeKHR::FIFO => "VSync",
            vk::PresentModeKHR::FIFO_RELAXED => "VSync (relaxed)",
            vk::PresentModeKHR::MAILBOX => "без VSync (mailbox)",
            vk::PresentModeKHR::IMMEDIATE => "без VSync",
            _ => "другой",
        }
    }

    /// Файлы сцен программы: тексты и папки, от которых считаются пути в них.
    pub fn files(&self) -> &crate::UserFiles {
        &self.files
    }

    /// Запоминает текст файла сцены «из файла»: его читает игра у программы
    /// (`GameHost::set_scene_file`), а новый мир графика получает через
    /// [`Self::accept_world`] или кадр.
    pub fn note_scene_file(&mut self, text: &str) {
        self.files.scene = Some(text.into());
    }

    /// Запоминает текст файла сцены «3D» (сцену из него собирает игра у программы и
    /// отдаёт в [`Self::set_space`]).
    pub fn note_space_file(&mut self, text: &str) {
        self.files.space = Some(text.into());
    }

    /// Папка, от которой считаются пути сцены «из файла» (скрипты, картинки): редактор
    /// открывает сцену из другой папки проекта.
    pub fn set_scene_dir(&mut self, dir: Option<std::path::PathBuf>) {
        self.files.scene_dir = dir;
    }

    /// Папка сцены «3D»: там ищутся `models/` и файлы моделей (М.2).
    pub fn set_space_dir(&mut self, dir: Option<std::path::PathBuf>) {
        self.files.space_dir = dir;
    }

    /// Новый мир 2D-сцены, который игра приняла сразу (файл прочёлся без потока
    /// загрузки): поле 2.5D-вида перепекается или считает выходы плит заново.
    pub fn accept_world(&mut self, accepted: Option<reyvec_frame::Accepted>) {
        if let Some(demo) = self.demo.as_mut() {
            demo.accept_world(accepted, None);
        }
    }

    /// Новая сцена «3D» для рисования: её прочёл и принял мир игры
    /// (`reyvec_scene::Game3d::load`).
    pub fn set_space(&mut self, space: reyvec_space::SpaceScene) {
        if let Some(demo) = self.demo.as_mut() {
            demo.set_space(space);
        }
    }

    /// Большие сцены грузятся на видеокарту в фоне, не останавливая кадры
    /// ([`Demo::set_background_uploads`]): для окна, где сидит человек.
    pub fn set_background_uploads(&mut self, on: bool) {
        if let Some(demo) = self.demo.as_mut() {
            demo.set_background_uploads(on);
        }
    }

    /// Сцена «3D», которая рисуется. `None` — кадр ещё не готов.
    pub fn space_scene(&self) -> Option<&reyvec_space::SpaceScene> {
        self.demo.as_ref().map(Demo::space_scene)
    }

    /// Время сцены «3D» в последнем кадре; `None` — «3D» не рисовалась.
    pub fn space_time(&self) -> Option<f32> {
        self.demo.as_ref().and_then(Demo::space_time)
    }

    /// Окно: картина и уровни детализации режутся в потоке загрузки (мир игры программа
    /// переводит на потоки сама).
    pub fn use_threads(&mut self) {
        if let Some(demo) = self.demo.as_mut() {
            demo.use_threads();
        }
    }

    /// Где и какой будет взрыв в сцене «3D» (9.15, Y). `None` — кадр ещё не готов.
    pub fn space_blast_spot(&self) -> Option<crate::BlastSpot> {
        self.demo.as_ref().map(Demo::space_blast_spot)
    }

    /// Правка земли сцены «3D» у рисования. `true` — земля изменилась (правку надо
    /// повторить у игры).
    pub fn space_edit_terrain(&mut self, edit: &reyvec_terrain::TerrainEdit) -> bool {
        self.demo
            .as_mut()
            .is_some_and(|d| d.space_edit_terrain(edit))
    }

    /// Физика сцены из файла для панели (6.13).
    pub fn physics_stats(&self) -> Option<reyvec_frame::PhysicsStats> {
        self.demo.as_ref().and_then(Demo::physics_stats)
    }

    /// Земля сцены из файла для панели (10.7).
    pub fn earth_stats(&self) -> Option<reyvec_frame::EarthInfo> {
        self.demo.as_ref().and_then(Demo::earth_stats)
    }

    /// Вода сцены из файла для панели (10.5).
    pub fn water_stats(&self) -> Option<reyvec_frame::WaterInfo> {
        self.demo.as_ref().and_then(Demo::water_stats)
    }

    /// Загрузка в фоне (5.4): что сейчас грузится и сколько стоила последняя загрузка.
    pub fn load_stats(&self) -> crate::LoadStats {
        self.demo.as_ref().map(Demo::load_stats).unwrap_or_default()
    }

    /// Свет и SDF-объекты: сколько в сцене и сколько на экране (5.5в).
    pub fn cull_stats(&self) -> crate::CullStats {
        self.demo.as_ref().map(Demo::cull_stats).unwrap_or_default()
    }

    /// Проверка загрузки (5.4): новая тяжёлая картина на стене сцены «из файла», в фоне
    /// или (`background == false`) прямо в кадре.
    pub fn load_picture(&mut self, background: bool) {
        if let Some(demo) = self.demo.as_mut() {
            demo.load_picture(background);
        }
    }

    /// Свои действия игры сцены из файла (9.13в); без сцены — пусто.
    pub fn file_actions(&self) -> std::sync::Arc<Vec<reyvec_frame::GameActionDesc>> {
        self.demo
            .as_ref()
            .map(|d| d.file_actions())
            .unwrap_or_default()
    }

    /// Камера идёт за персонажем игрока.
    pub fn follow(&self) -> bool {
        self.demo.as_ref().is_some_and(Demo::follow)
    }

    /// Включает или выключает камеру за персонажем.
    pub fn set_follow(&mut self, on: bool) {
        if let Some(demo) = self.demo.as_mut() {
            demo.set_follow(on);
        }
    }

    /// Частицы сцены «из файла» (6.6); нет в других сценах.
    pub fn particle_stats(&self) -> Option<crate::ParticleStats> {
        let demo = self.demo.as_ref()?;
        (self.scene() == DemoScene::File).then(|| demo.particle_stats())
    }

    /// Герой сцены из файла в рисуемом кадре.
    pub fn file_player(&self) -> Option<reyvec_frame::PlayerView> {
        self.demo.as_ref().and_then(Demo::file_player)
    }

    /// Твёрдое сцены из файла в рисуемом кадре.
    pub fn file_solids(&self) -> &[reyvec_frame::Collider] {
        self.demo.as_ref().map_or(&[], Demo::file_solids)
    }

    /// Точка уровня на экране, x, y от -1 до 1 (y вверх): как её показывает нынешний
    /// вид, плоский или 2.5D (И.9).
    pub fn level_point(&self, at: [f32; 2], aspect: f32) -> Option<[f32; 2]> {
        self.demo.as_ref()?.level_point(at, aspect)
    }

    /// Цели и враги сцены из файла в рисуемом кадре (И.9).
    pub fn file_targets(&self) -> &[reyvec_frame::TargetView] {
        self.demo.as_ref().map_or(&[], Demo::file_targets)
    }

    /// Хозяин уровня сцены из файла (Дм.8), если он цел.
    pub fn file_boss(&self) -> Option<&reyvec_frame::BossView> {
        self.demo.as_ref().and_then(Demo::file_boss)
    }

    /// Подсказка сцены из файла (Дм.8с).
    pub fn file_hint(&self) -> Option<&str> {
        self.demo.as_ref().and_then(Demo::file_hint)
    }

    /// Монеты уровня сцены из файла (Дм.8): взято и всего.
    pub fn file_coins(&self) -> [u32; 2] {
        self.demo.as_ref().map_or([0, 0], Demo::file_coins)
    }

    /// Файлы звука сцены из файла (Зв.1).
    pub fn file_sounds(&self) -> std::sync::Arc<Vec<String>> {
        self.demo
            .as_ref()
            .map(|d| d.file_sounds())
            .unwrap_or_default()
    }

    /// Предметы с разговором в рисуемом кадре (МС.4).
    pub fn file_talkers(&self) -> &[reyvec_frame::TalkerView] {
        self.demo.as_ref().map_or(&[], Demo::file_talkers)
    }

    /// «Места» с подписями в рисуемом кадре (Жн.5).
    pub fn file_spots(&self) -> &[reyvec_frame::SpotView] {
        self.demo.as_ref().map_or(&[], Demo::file_spots)
    }

    /// Курсор над «Местом» у героя по щелчку (Жн.14): показать руку.
    pub fn cursor_on_spot(&self) -> bool {
        self.demo.as_ref().is_some_and(Demo::cursor_on_spot)
    }

    /// Скрипты сцены из файла (6.9).
    pub fn script_info(&self) -> Option<reyvec_frame::ScriptInfo> {
        self.demo.as_ref().and_then(Demo::script_info)
    }

    /// Экраны интерфейса в мире сцены «3D» (И.7): имя (`ui` у `Screen`) и размер картинки.
    /// Их интерфейс игра отдаёт в [`Self::set_world_ui`].
    pub fn space_screens(&self) -> Vec<(String, [u32; 2])> {
        self.demo
            .as_ref()
            .map_or_else(Vec::new, Demo::space_screens)
    }

    /// Экран интерфейса в мире под мышью (И.7б): `cursor` — точка окна в пикселях.
    /// Имя экрана (`ui` у `Screen`) и точка на его картинке в пикселях, если мышь над
    /// экраном сцены «3D» и его ничто не заслоняет.
    pub fn world_screen_at(&self, cursor: [f32; 2]) -> Option<(String, [f32; 2])> {
        let (at, aspect) = self.space_point(cursor)?;
        self.demo.as_ref()?.space_screen_at(at, aspect)
    }

    /// Камера «поднести к лицу» (И.7в): прямо перед экраном в мире под мышью `cursor`
    /// (точка окна), а если мышь не над экраном или её нет — под серединой кадра.
    /// `None` — экрана там нет.
    pub fn close_up_camera(&self, cursor: Option<[f32; 2]>) -> Option<reyvec_sdf::Camera3D> {
        let demo = self.demo.as_ref()?;
        let rect = self.space_rect();
        let middle = [
            rect[0] as f32 + rect[2] as f32 * 0.5,
            rect[1] as f32 + rect[3] as f32 * 0.5,
        ];
        let (face, aspect) = cursor.into_iter().chain([middle]).find_map(|c| {
            let (at, aspect) = self.space_point(c)?;
            Some((demo.space_screen_face_at(at, aspect)?, aspect))
        })?;
        Some(reyvec_sdf::Camera3D::facing(
            face.center,
            face.normal,
            face.size,
            aspect,
        ))
    }

    /// Прямоугольник окна, где рисуется сцена: x, y, ширина, высота.
    fn space_rect(&self) -> [u32; 4] {
        self.view_rect()
            .unwrap_or([0, 0, self.extent.width, self.extent.height])
    }

    /// Точка окна `cursor` (пиксели) как точка картинки сцены «3D» (x, y от −1 до 1, y
    /// вверх) и соотношение сторон картинки. `None` — не сцена «3D» или мимо картинки.
    fn space_point(&self, cursor: [f32; 2]) -> Option<([f32; 2], f32)> {
        if self.scene != DemoScene::Space {
            return None;
        }
        let rect = self.space_rect();
        let (w, h) = (rect[2].max(1) as f32, rect[3].max(1) as f32);
        let x = (cursor[0] - rect[0] as f32) / w;
        let y = (cursor[1] - rect[1] as f32) / h;
        if !(0.0..=1.0).contains(&x) || !(0.0..=1.0).contains(&y) {
            return None;
        }
        Some(([x * 2.0 - 1.0, 1.0 - y * 2.0], w / h))
    }

    /// То, что в руке, в сцене «3D» (И.7г): насколько достано и поднесено к лицу, от 0
    /// до 1.
    pub fn set_space_hand(&mut self, lift: f32, face: f32) {
        if let Some(d) = self.demo.as_mut() {
            d.set_space_hand(lift, face);
        }
    }

    /// Значки над моделями сцены «3D» в последнем кадре (И.9б): где точка над каждой
    /// моделью на экране и видна ли она из камеры. Пусто вне сцены «3D».
    pub fn space_marks(&self) -> &[crate::SpaceMark] {
        match self.demo.as_ref() {
            Some(d) if self.scene == DemoScene::Space => d.space_marks(),
            _ => &[],
        }
    }

    /// Есть ли в сцене «3D» экран в руке (`held: true`, И.7г).
    pub fn space_has_held_screen(&self) -> bool {
        self.scene == DemoScene::Space
            && self.demo.as_ref().is_some_and(Demo::space_has_held_screen)
    }

    /// Сколько предметов в сцене «3D».
    pub fn space_objects(&self) -> usize {
        self.demo.as_ref().map_or(0, Demo::space_objects)
    }

    /// Включена ли сетка отсева в последнем объёмном кадре (сцена «3D» или 2.5D-вид).
    pub fn space_culling(&self) -> bool {
        self.demo.as_ref().is_some_and(Demo::space_culling)
    }

    /// Сглаживание краёв форм сцены «3D» (7.6о): включено ли и умеет ли видеокарта.
    pub fn space_smooth(&self) -> (bool, bool) {
        self.demo
            .as_ref()
            .map_or((false, false), Demo::space_smooth)
    }

    /// Запечённое поле расстояний сцены «3D» (7.10б): включено ли и умеет ли видеокарта.
    pub fn space_field(&self) -> (bool, bool) {
        self.demo.as_ref().map_or((false, false), Demo::space_field)
    }

    /// Затенение в углах из поля (7.10г): включено ли и можно ли.
    pub fn space_ao_field(&self) -> (bool, bool) {
        self.demo
            .as_ref()
            .map_or((false, false), Demo::space_ao_field)
    }

    /// Режим 3D «треугольники» (8.20б).
    pub fn space_triangles(&self) -> bool {
        self.demo.as_ref().is_some_and(|d| d.space_triangles())
    }

    /// Замер пересчёта запечённого поля (IsoClay, С.0г): кубики поля у шара (середина,
    /// радиус) пересчитываются каждый кадр; `None` — как обычно.
    pub fn set_space_field_stress(&mut self, sphere: Option<(glam::Vec3, f32)>) {
        if let Some(demo) = self.demo.as_mut() {
            demo.set_space_field_stress(sphere);
        }
    }

    /// Кубиков поля в последнем кадре: всего и с формами рядом.
    pub fn space_field_bricks(&self) -> (usize, usize) {
        self.demo.as_ref().map_or((0, 0), Demo::space_field_bricks)
    }

    /// Сетки форм для режима «треугольники» построены и не строятся заново (замер
    /// IsoClay, С.0, ждёт их, прежде чем считать кадры).
    pub fn space_meshes_ready(&self) -> bool {
        self.demo.as_ref().is_some_and(|d| d.space_meshes_ready())
    }

    /// Сглаживание 3D по картинке вместо лучей краёв (8.12а).
    pub fn post_aa(&self) -> bool {
        self.demo.as_ref().is_some_and(|d| d.post_aa())
    }

    /// Счётчики лучей 3D (7.18д2): включены ли и умеет ли видеокарта.
    pub fn space_counters(&self) -> (bool, bool) {
        self.demo
            .as_ref()
            .map_or((false, false), |d| d.space_counters(&self.ctx))
    }

    /// Замер «краёв 3D» по частям (8.1).
    pub fn edge_probe(&self) -> crate::EdgeProbe {
        self.demo
            .as_ref()
            .map_or(crate::EdgeProbe::Off, |d| d.edge_probe())
    }

    /// Складки без доп. лучей в «краях 3D» (8.2).
    pub fn edge_creases(&self) -> bool {
        self.demo.as_ref().is_none_or(|d| d.edge_creases())
    }

    /// Точные тени краёв только у границы тени (8.2б).
    pub fn edge_shadow_reuse(&self) -> bool {
        self.demo.as_ref().is_none_or(|d| d.edge_shadow_reuse())
    }

    /// Края: два луча вдали (8.11б).
    pub fn edge_far(&self) -> bool {
        self.demo.as_ref().is_some_and(|d| d.edge_far())
    }

    /// Тени моделей картами (Тр.1): включены ли.
    pub fn model_shadow_maps(&self) -> bool {
        self.demo.as_ref().is_some_and(|d| d.model_shadow_maps())
    }

    /// Тени моделей от кирпичей поля (8.15): включено ли.
    pub fn brick_shadows(&self) -> bool {
        self.demo.as_ref().is_none_or(|d| !d.plane_shadows())
    }

    /// Длинный шаг в пустоте (7.18д4): включён ли.
    pub fn space_free(&self) -> bool {
        self.demo.as_ref().is_none_or(|d| d.space_free())
    }

    /// Тени через RT-ядра (опыт Р1): `None` — видеокарта не умеет, иначе включены ли.
    pub fn space_rt(&self) -> Option<bool> {
        self.demo.as_ref().and_then(|d| d.space_rt())
    }

    /// Замер фильтра на тензорных ядрах (опыт Р4): включён ли, размер картинки (номер в
    /// [`crate::BENCH_SIZES`]) и есть ли тензорные ядра.
    pub fn tensor_bench(&self) -> (bool, usize, bool) {
        self.demo
            .as_ref()
            .map_or((false, 0, false), |d| d.tensor_bench())
    }

    /// Тени из прошлого кадра, пока камера стоит (опыт Р3): включены ли.
    pub fn shadow_reuse(&self) -> bool {
        self.demo.as_ref().is_some_and(|d| d.shadow_reuse())
    }

    /// Кэш солнца (опыт Р2): `None` — не умеет, иначе включён ли.
    pub fn sun_cache(&self) -> Option<bool> {
        self.demo.as_ref().and_then(|d| d.sun_cache())
    }

    /// Сетка отсева по плотным коробкам предметов (8.8а): включена ли.
    pub fn space_boxes(&self) -> bool {
        self.demo.as_ref().is_none_or(|d| d.space_boxes())
    }

    /// Отражения у блестящих материалов сцены «3D» (Л1): включены ли.
    pub fn reflections(&self) -> bool {
        self.demo.as_ref().is_none_or(|d| d.reflections())
    }

    /// Эталон 3D (трассировка путей с накоплением): включён ли.
    pub fn path_ref(&self) -> bool {
        self.demo.as_ref().is_some_and(|d| d.path_ref())
    }

    /// Режим «качество» (трассировка путей каждый кадр): включён ли.
    pub fn path_live(&self) -> bool {
        self.demo.as_ref().is_some_and(|d| d.path_live())
    }

    /// ReSTIR GI режима «качество»: включён ли.
    pub fn path_gi(&self) -> bool {
        self.demo.as_ref().is_none_or(|d| d.path_gi())
    }

    /// ReSTIR GI: новый отскок у одного пикселя из 4 за кадр.
    pub fn path_gi_quarter(&self) -> bool {
        self.demo.as_ref().is_none_or(|d| d.path_gi_quarter())
    }

    /// Кэш света режима «качество»: включён ли.
    pub fn path_cache(&self) -> bool {
        self.demo.as_ref().is_none_or(|d| d.path_cache())
    }

    /// Шумодав режима «качество»: включён ли.
    pub fn path_denoise(&self) -> bool {
        self.demo.as_ref().is_none_or(|d| d.path_denoise())
    }

    /// ReSTIR DI в режиме «качество»: включён ли.
    pub fn path_restir(&self) -> bool {
        self.demo.as_ref().is_none_or(|d| d.path_restir())
    }

    /// Сколько кадров накопил эталон 3D; `None` — выключен.
    pub fn path_samples(&self) -> Option<u32> {
        self.demo.as_ref().and_then(|d| d.path_samples())
    }

    /// Размытые отражения шероховатых материалов (Л2): включены ли.
    pub fn glossy(&self) -> bool {
        self.demo.as_ref().is_none_or(|d| d.glossy())
    }

    /// Резкость RCAS после растяжения FSR 1: включена ли.
    pub fn space_rcas(&self) -> bool {
        self.demo.as_ref().is_none_or(|d| d.space_rcas())
    }

    /// Растяжение уменьшенной «3D» через FSR 1: включено ли.
    pub fn space_fsr1(&self) -> bool {
        self.demo.as_ref().is_some_and(|d| d.space_fsr1())
    }

    /// Отсев кусочков моделей, закрытых другими (Кл.2): включён ли.
    pub fn model_occlusion(&self) -> bool {
        self.demo.as_ref().is_none_or(|d| d.model_occlusion())
    }

    /// Кусочки моделей из файлов (Кл.1): включены ли.
    pub fn model_clusters(&self) -> bool {
        self.demo.as_ref().is_none_or(|d| d.model_clusters())
    }

    /// Кусочки моделей только в больших сценах: включено ли.
    pub fn model_clusters_auto(&self) -> bool {
        self.demo.as_ref().is_none_or(|d| d.model_clusters_auto())
    }

    /// Шаг луча отсеивает предметы и по коробке (М.1в): включено ли.
    pub fn space_object_boxes(&self) -> bool {
        self.demo.as_ref().is_none_or(|d| d.space_object_boxes())
    }

    /// Выдавливание через поле слоя в сцене «3D» (опыт 7.18б): включено ли и есть ли в
    /// кадре фигуры, которые подменяются.
    pub fn space_extrude_field(&self) -> (bool, bool) {
        self.demo
            .as_ref()
            .map_or((false, false), Demo::space_extrude_field)
    }

    /// 2.5D-вид уровня из файла (7.9): включён ли.
    pub fn level_view(&self) -> bool {
        self.demo.as_ref().is_some_and(Demo::level_view)
    }

    /// Мир с объёмом и листом (С.4): где лист стоит в объёме (`None` — обычные сцены).
    /// Сцена «из файла» тогда рисует лист в кадре объёма, F2 меняет плоский вид на
    /// объёмный.
    pub fn set_world_sheet(&mut self, sheet: Option<reyvec_frame::Sheet>) {
        if let Some(demo) = self.demo.as_mut() {
            demo.set_world_sheet(sheet);
        }
    }

    /// Открыт мир с объёмом и листом (С.4).
    pub fn world_view(&self) -> bool {
        self.demo
            .as_ref()
            .is_some_and(|d| d.world_sheet(crate::DemoScene::File).is_some())
    }

    /// Облёт 2.5D-вида мышью: ещё `yaw` градусов влево-вправо и `pitch` вверх-вниз.
    pub fn orbit_level(&mut self, yaw: f32, pitch: f32) {
        if let Some(demo) = self.demo.as_mut() {
            demo.orbit_level(yaw, pitch);
        }
    }

    /// Как рисуется 2.5D-вид (7.9б).
    pub fn level_render(&self) -> crate::LevelRender {
        self.demo
            .as_ref()
            .map_or_else(Default::default, Demo::level_render)
    }

    /// Поле уровня 2.5D-вида (7.18в): печётся, готово (размер, сколько в нём) или нет.
    pub fn level_field(&self) -> crate::LevelFieldStatus {
        self.demo
            .as_ref()
            .map_or_else(Default::default, Demo::level_field_status)
    }

    /// Возвращает 2.5D-вид из облёта к обычному.
    pub fn reset_level_orbit(&mut self) {
        if let Some(demo) = self.demo.as_mut() {
            demo.reset_level_orbit();
        }
    }

    /// Разрешение сцены «3D» (7.14).
    pub fn space_scale(&self) -> crate::SpaceScale {
        self.demo
            .as_ref()
            .map_or_else(Default::default, Demo::space_scale)
    }

    /// Лучи сцены «3D» вычислительным шейдером: попросил ли файл и шли ли так лучи.
    pub fn space_compute(&self) -> (bool, bool) {
        self.demo
            .as_ref()
            .map_or((false, false), Demo::space_compute)
    }

    /// Отсев по взгляду сцены «3D»: объектов в кадре и всего (`None` — выключен).
    pub fn space_in_view(&self) -> Option<(usize, usize)> {
        self.demo
            .as_ref()
            .and_then(Demo::space_in_view)
            .map(|s| (s.kept, s.total))
    }

    /// Сетка отсева последнего кадра сцены «3D» (`None` — её не было).
    pub fn space_grid(&self) -> Option<crate::GridStats> {
        self.demo.as_ref().and_then(Demo::space_grid)
    }

    /// Счётчики последнего кадра сцены «3D» или 2.5D-вида (7.18б): время процессора,
    /// объекты и слова сцены, пиксели края (`None` — кадр был не объёмный).
    pub fn space_stats(&self) -> Option<crate::SpaceStats> {
        self.demo.as_ref().and_then(Demo::space_stats)
    }

    /// Текст ошибки шейдера, если сохранённый шейдер не собрался (работает прошлая версия).
    pub fn shader_error(&self) -> Option<String> {
        self.shaders.error()
    }

    /// Сколько видеокарта потратила на недавний кадр и его проходы. Замер приходит с
    /// опозданием на пару кадров (пока видеокарта их доделывает). `None`, если замеров нет.
    pub fn gpu_timings(&self) -> Option<&GpuFrameTimings> {
        self.timer.as_ref().and_then(GpuTimer::last)
    }

    /// Как устроен последний нарисованный кадр: проходы, барьеры, временные картинки.
    pub fn last_graph(&self) -> Option<&GraphReport> {
        self.last_graph.as_ref()
    }

    /// Попросить снимок кадра: следующий нарисованный кадр (с панелью, как на экране)
    /// скопируется в память, а через пару кадров его отдаст [`Self::take_snapshot`].
    /// `false`, если видеокарта не умеет копировать картинки окна.
    pub fn request_snapshot(&mut self) -> bool {
        if self.snapshot_supported {
            self.snapshot_requested = true;
        }
        self.snapshot_supported
    }

    /// Готовый снимок кадра, если он есть (каждый снимок отдаётся один раз, старые
    /// раньше новых).
    pub fn take_snapshot(&mut self) -> Option<FrameImage> {
        self.snapshot_ready.pop_front()
    }

    /// Запись ролика (Рл.1): `true` — снимок каждого кадра; они приходят через
    /// [`Self::take_snapshot`] на пару кадров позже, по порядку. `false`, если видеокарта
    /// не умеет копировать картинки окна.
    pub fn set_recording(&mut self, on: bool) -> bool {
        self.recording = on && self.snapshot_supported;
        self.snapshot_supported
    }

    /// Окно просмотра: кадр сцены рисуется только в прямоугольнике `[x, y, ширина,
    /// высота]` (пиксели окна), а не под панелями редактора — меньше пикселей, кадр
    /// дешевле. `None` — сцена на всё окно. Видеокарта не умеет копировать в картинки
    /// окна — сцена тоже на всё окно.
    pub fn set_view_rect(&mut self, rect: Option<[u32; 4]>) {
        self.view_rect = rect;
    }

    /// Ровный фон в окне просмотра вместо сцены (цвет линейный, RGBA): интерфейс игры
    /// рисуется на нём, без уровня позади (редактор экранов). `None` — снова сцена.
    /// Работает только вместе с [`Self::set_view_rect`]. Пока фон стоит, сцена «замирает»:
    /// её кадр не готовится и не рисуется (видеокарта не работает зря), всё загруженное
    /// остаётся на месте и сразу рисуется снова, когда фон убрали.
    pub fn set_scene_backdrop(&mut self, color: Option<[f32; 4]>) {
        self.backdrop = color;
    }

    /// Умеет ли видеокарта рисовать сцену только в окне просмотра.
    pub fn view_rect_supported(&self) -> bool {
        self.copy_to_window
    }

    /// Прямоугольник, где рисуется сцена в этом кадре (`None` — всё окно).
    pub fn view_rect(&self) -> Option<[u32; 4]> {
        if !self.copy_to_window {
            return None;
        }
        view_rect_in(self.view_rect?, [self.extent.width, self.extent.height])
    }

    /// Размер картинки окна в пикселях.
    pub fn extent(&self) -> [u32; 2] {
        [self.extent.width, self.extent.height]
    }

    /// Следит ли движок за файлами шейдеров.
    pub fn shaders_hot_reload(&self) -> bool {
        self.shaders.is_watching()
    }

    /// Сообщить, что окно поменяло размер: swapchain пересоздастся перед следующим кадром.
    pub fn resize(&mut self) {
        self.needs_recreate = true;
    }

    /// Интерфейс игры для следующих кадров (решение 0022): списки рисования экранов
    /// `reyvec-ui`, атлас его букв и номер версии файла (`key`). Атлас загружается на
    /// видеокарту, только когда `key` поменялся. Слоёв несколько, снизу вверх (полоска
    /// здоровья под меню); пусто — интерфейса нет.
    pub fn set_game_ui(
        &mut self,
        ui: &[(&reyvec_ui::UiDraw, &reyvec_text::GlyphAtlas, u64)],
    ) -> Result<(), GpuError> {
        match (self.game_ui.as_mut(), self.resources.as_mut()) {
            (Some(r), Some(res)) => r.set(&self.ctx, res, ui),
            _ => Ok(()),
        }
    }

    /// Экраны интерфейса в мире (И.7) для следующих кадров: каждый рисуется в свою
    /// картинку, а 3D кладёт её на `Screen` с тем же `ui` в файле сцены. Пусто — экранов
    /// в мире нет (на экранах сцены заглушка).
    pub fn set_world_ui(&mut self, screens: &[crate::WorldUi<'_>]) -> Result<(), GpuError> {
        if let (Some(r), Some(res)) = (self.game_ui.as_mut(), self.resources.as_mut()) {
            r.set_world(&self.ctx, res, screens)?;
            if let Some(demo) = self.demo.as_mut() {
                demo.set_world_screens(r.world_textures());
            }
        }
        Ok(())
    }

    /// Рисует один кадр. `size`: текущий размер окна в пикселях, `time`: секунды с запуска,
    /// `ui`: панель egui поверх кадра (если есть).
    /// Применяет поменявшиеся настройки кадра ([`Self::settings_mut`]).
    fn apply_settings(&mut self) {
        if self.applied.as_ref() == Some(&self.settings) {
            return;
        }
        if let (Some(demo), Some(res)) = (self.demo.as_mut(), self.resources.as_ref()) {
            demo.apply_settings(
                &self.settings,
                self.applied.as_ref(),
                &self.ctx,
                res,
                &self.shaders,
            );
            self.applied = Some(self.settings);
        }
    }

    /// Что кадру в момент `time` нужно от игры (шаг Д.7г). Хозяин берёт это у игры
    /// ([`crate::GamePort::world`], фигуры кладутся в [`Self::shapes_mut`]) и отдаёт в
    /// [`Self::render`] — сама графика игру в кадре не зовёт.
    pub fn world_ask(&mut self, time: f32) -> crate::WorldAsk {
        let frozen = self.view_rect().is_some() && self.backdrop.is_some();
        let scene = self.scene;
        match self.demo.as_mut() {
            Some(demo) => crate::WorldAsk {
                freeze_if_idle: frozen && !demo.loading_busy(),
                ..demo.world_ask(scene, time)
            },
            None => crate::WorldAsk::default(),
        }
    }

    /// Набор фигур графики: в него игра кладёт формы мира. `None` — кадр ещё не готов.
    pub fn shapes_mut(&mut self) -> Option<&mut reyvec_vector::ShapeLibrary> {
        self.demo.as_mut().map(Demo::shapes_mut)
    }

    /// Рисует кадр в момент `time`; `world` — мир к кадру, взятый у игры по
    /// [`Self::world_ask`].
    pub fn render(
        &mut self,
        size: [u32; 2],
        time: f32,
        world: crate::WorldFeed,
        ui: Option<UiFrame>,
    ) -> Result<FrameStatus, GpuError> {
        let mut world = world;
        if let Some(demo) = self.demo.as_mut() {
            demo.accept_world(world.accepted.take(), world.last_load.take());
        }
        let mut ui = ui;
        if let Some(ui) = ui.as_mut() {
            self.ui_textures
                .append(std::mem::take(&mut ui.textures_delta));
        }
        let ui = ui.as_ref();
        if size[0] == 0 || size[1] == 0 {
            return Ok(FrameStatus::Skipped);
        }
        if self.needs_recreate && !self.recreate_swapchain(size)? {
            return Ok(FrameStatus::Skipped);
        }
        self.apply_settings();
        let changed = self.shaders.poll();
        if !changed.is_empty()
            && let (Some(demo), Some(res)) = (self.demo.as_mut(), self.resources.as_ref())
        {
            // SAFETY: ждём, пока видеокарта перестанет использовать старые конвейеры.
            unsafe { self.ctx.device.device_wait_idle() }.ctx("ожидание видеокарты")?;
            demo.reload(&self.ctx, res, &mut self.shaders, &changed);
            if let Some(ui) = self.ui.as_mut() {
                ui.reload(&self.ctx, res, &mut self.shaders, &changed);
            }
            if let Some(ui) = self.game_ui.as_mut() {
                ui.reload(&self.ctx, res, &mut self.shaders, &changed);
            }
        }
        if let (Some(demo), Some(res)) = (self.demo.as_mut(), self.resources.as_ref())
            && demo.msaa() != demo.msaa_supported(self.msaa_wanted)
        {
            // SAFETY: ждём, пока видеокарта перестанет использовать старые конвейеры.
            unsafe { self.ctx.device.device_wait_idle() }.ctx("ожидание видеокарты")?;
            demo.set_msaa(&self.ctx, res, &self.shaders, self.msaa_wanted)?;
        }
        if let (Some(demo), Some(res)) = (self.demo.as_mut(), self.resources.as_ref())
            && demo.compact_scene() != (self.compact_scene_wanted && demo.compact_scene_supported())
        {
            // SAFETY: ждём, пока видеокарта перестанет использовать старые конвейеры.
            unsafe { self.ctx.device.device_wait_idle() }.ctx("ожидание видеокарты")?;
            demo.set_compact_scene(&self.ctx, res, &self.shaders, self.compact_scene_wanted)?;
        }
        let shader_error = self.shaders.error().is_some();
        let in_flight = self.frames[self.frame_index].in_flight;
        {
            let _zone = crate::cpu_zone!("ожидание видеокарты");
            // SAFETY: забор принадлежит этому устройству.
            unsafe {
                self.ctx
                    .device
                    .wait_for_fences(&[in_flight], true, u64::MAX)
            }
            .ctx("ожидание кадра")?;
        }
        if let Some(timer) = self.timer.as_mut() {
            timer.begin_frame(&self.ctx, self.frame_index)?;
        }
        let done = self
            .snapshot_pending
            .iter()
            .position(|p| p.slot == self.frame_index);
        if let Some(i) = done
            && let Some(res) = self.resources.as_mut()
        {
            let p = self.snapshot_pending.remove(i);
            // Кадр со снимком закончен (его забор дождались выше): читаем пиксели.
            let len = (p.width * p.height * 4) as usize;
            if let Some(mut rgba) = res.read_buffer(p.buffer, len) {
                if p.bgra {
                    for px in rgba.chunks_exact_mut(4) {
                        px.swap(0, 2);
                    }
                }
                self.snapshot_ready.push_back(FrameImage {
                    width: p.width,
                    height: p.height,
                    rgba,
                });
            }
            res.destroy_buffer(p.buffer);
        }
        // Забор этой ячейки дождались, значит кадр, что был в ней раньше, закончен.
        let completed = self.frame_number.checked_sub(FRAMES_IN_FLIGHT as u64);
        self.transients
            .begin_frame(&self.ctx, self.frame_number, completed);
        self.collect_retired(completed)?;

        let device = &self.ctx.device;
        let frame = &self.frames[self.frame_index];
        if let Some(res) = self.resources.as_mut() {
            res.begin_frame(&self.ctx, self.frame_number, completed);
            if let Some(demo) = self.demo.as_mut() {
                demo.update(&self.ctx, res, time, self.scene)?;
            }
        }

        let acquire_zone = crate::cpu_zone!("получение картинки окна");
        // SAFETY: swapchain и семафор живы; семафор не ждёт ни одна отправка.
        let acquired = unsafe {
            self.swapchain_loader.acquire_next_image(
                self.swapchain,
                u64::MAX,
                frame.image_available,
                vk::Fence::null(),
            )
        };
        let image_index = match acquired {
            Ok((index, suboptimal)) => {
                if suboptimal {
                    self.needs_recreate = true;
                }
                index as usize
            }
            Err(vk::Result::ERROR_OUT_OF_DATE_KHR) => {
                self.needs_recreate = true;
                return Ok(FrameStatus::Skipped);
            }
            Err(e) => {
                return Err(GpuError::Vulkan {
                    what: "получение изображения",
                    result: e,
                });
            }
        };

        drop(acquire_zone);
        let record_zone = crate::cpu_zone!("запись кадра");
        let image = self.images[image_index];
        let view = self.views[image_index];
        let render_finished = self.render_finished[image_index];
        let extent = self.extent;
        let view_rect = self.view_rect();
        // Сцена рисуется в окно просмотра: её кадр размером с него.
        let scene_extent = view_rect.map_or(extent, |r| vk::Extent2D {
            width: r[2],
            height: r[3],
        });

        // SAFETY: забор кадра дождались, значит его командный буфер свободен.
        // Все объекты принадлежат этому устройству и живы до конца кадра.
        unsafe {
            device
                .reset_fences(&[frame.in_flight])
                .ctx("сброс забора")?;
            device
                .reset_command_pool(frame.pool, vk::CommandPoolResetFlags::empty())
                .ctx("сброс командного пула")?;
            let begin = vk::CommandBufferBeginInfo::default()
                .flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT);
            device
                .begin_command_buffer(frame.cmd, &begin)
                .ctx("запись команд")?;

            // Сцену закрывает ровный фон — её кадр не нужен: сцена замирает целиком (и
            // подготовка, и проходы), чтобы её кэши не решили, что кадр нарисован. Пока
            // уровень грузится в фоне, кадр готовится: загрузка не встаёт.
            let scene_frozen = view_rect.is_some()
                && self.backdrop.is_some()
                && !world.loading
                && !self.demo.as_ref().is_some_and(Demo::loading_busy);
            if let (Some(demo), Some(res)) = (self.demo.as_mut(), self.resources.as_mut()) {
                let data = (!scene_frozen).then(|| {
                    demo.prepare(
                        &self.ctx,
                        res,
                        self.frame_index,
                        scene_extent,
                        time,
                        shader_error,
                        self.scene,
                        world,
                    )
                });
                if let Some(data) = data.as_ref() {
                    demo.ensure_solid_shade(&self.ctx, res, &self.shaders, data);
                }
                let demo = &*demo;
                let ui_data = match (ui, self.ui.as_mut()) {
                    (Some(frame), Some(renderer)) => {
                        let mut textures = std::mem::take(&mut self.ui_textures);
                        let prepared = renderer.prepare(
                            &self.ctx,
                            res,
                            self.frame_index,
                            frame,
                            &textures,
                            extent,
                        );
                        // Изменения применены (или кадр всё равно не удался): egui проверяет,
                        // что их не выбросили молча.
                        textures.clear();
                        Some(prepared?)
                    }
                    _ => None,
                };
                let mut game_ui_data = match self.game_ui.as_mut() {
                    Some(r) => r.prepare(&self.ctx, res, self.frame_index, scene_extent, time)?,
                    None => None,
                };
                let slot = self.frame_index;
                let snapshot = if (self.snapshot_requested || self.recording)
                    && !self.snapshot_pending.iter().any(|p| p.slot == slot)
                    && self.snapshot_supported
                {
                    self.snapshot_requested = false;
                    let id = res.create_buffer(
                        &self.ctx,
                        u64::from(extent.width) * u64::from(extent.height) * 4,
                        vk::BufferUsageFlags::TRANSFER_DST,
                        BufferMemory::GpuToCpu,
                        "снимок кадра",
                    )?;
                    self.snapshot_pending.push(PendingSnapshot {
                        slot: self.frame_index,
                        buffer: id,
                        width: extent.width,
                        height: extent.height,
                        bgra: matches!(
                            self.format.format,
                            vk::Format::B8G8R8A8_SRGB | vk::Format::B8G8R8A8_UNORM
                        ),
                    });
                    res.buffer_raw(id)
                } else {
                    None
                };
                let res = &*res;
                let mut graph = RenderGraph::new();
                // Картинку окна только что выдал acquire: содержимого нет, рисовать в неё
                // можно после семафора image_available (он ждёт на стадии вывода цвета).
                let target = graph.import(
                    "окно",
                    image,
                    view,
                    extent,
                    self.format.format,
                    ImageState {
                        layout: vk::ImageLayout::UNDEFINED,
                        stage: vk::PipelineStageFlags2::COLOR_ATTACHMENT_OUTPUT,
                        access: vk::AccessFlags2::NONE,
                    },
                    Some(Access::Present),
                );
                // Экраны в мире (И.7) — до сцены: 3D читает их картинки.
                if let (Some(d), Some(r)) = (game_ui_data.as_mut(), self.game_ui.as_ref()) {
                    r.add_world_passes(&mut graph, &res.bindless, d);
                }
                match view_rect {
                    Some(rect) => {
                        let scene =
                            graph.create("окно просмотра", scene_extent, self.format.format);
                        if let Some(data) = data {
                            demo.add_passes(&mut graph, &res.bindless, data, scene);
                        }
                        if let Some(color) = self.backdrop {
                            add_backdrop_pass(&mut graph, scene, color);
                        }
                        if let (Some(d), Some(r)) = (game_ui_data, self.game_ui.as_ref()) {
                            r.add_pass(&mut graph, &res.bindless, d, scene);
                        }
                        add_view_pass(&mut graph, scene, target, rect);
                    }
                    None => {
                        if let Some(data) = data {
                            demo.add_passes(&mut graph, &res.bindless, data, target);
                        }
                        if let (Some(d), Some(r)) = (game_ui_data, self.game_ui.as_ref()) {
                            r.add_pass(&mut graph, &res.bindless, d, target);
                        }
                    }
                }
                if let (Some(data), Some(renderer)) = (ui_data, self.ui.as_ref()) {
                    renderer.add_pass(&mut graph, &res.bindless, data, target);
                }
                if let Some(buffer) = snapshot {
                    add_snapshot_pass(&mut graph, target, buffer);
                }
                let report = graph.execute(
                    &self.ctx,
                    frame.cmd,
                    &mut self.transients,
                    &res.bindless,
                    self.frame_number,
                    self.timer.as_mut(),
                )?;
                if self.last_graph.as_ref().map(|g| &g.passes) != Some(&report.passes) {
                    tracing::info!("Граф кадра: {}", report.describe());
                }
                self.last_graph = Some(report);
            }

            device
                .end_command_buffer(frame.cmd)
                .ctx("конец записи команд")?;

            let wait = [vk::SemaphoreSubmitInfo::default()
                .semaphore(frame.image_available)
                .stage_mask(vk::PipelineStageFlags2::COLOR_ATTACHMENT_OUTPUT)];
            let signal = [vk::SemaphoreSubmitInfo::default()
                .semaphore(render_finished)
                .stage_mask(vk::PipelineStageFlags2::ALL_COMMANDS)];
            let cmds = [vk::CommandBufferSubmitInfo::default().command_buffer(frame.cmd)];
            let submit = vk::SubmitInfo2::default()
                .wait_semaphore_infos(&wait)
                .command_buffer_infos(&cmds)
                .signal_semaphore_infos(&signal);
            device
                .queue_submit2(self.ctx.queue, &[submit], frame.in_flight)
                .ctx("отправка кадра")?;
        }

        drop(record_zone);
        let _present_zone = crate::cpu_zone!("показ кадра");
        let wait_present = [render_finished];
        let swapchains = [self.swapchain];
        let indices = [image_index as u32];
        let mut present = vk::PresentInfoKHR::default()
            .wait_semaphores(&wait_present)
            .swapchains(&swapchains)
            .image_indices(&indices);
        let present_fence = if self.ctx.present_fences {
            let f = self.present_fences.take(&self.ctx.device)?;
            // Забор числится в работе сразу: даже если показ вернёт ошибку, мы его не
            // переиспользуем, пока он не сработает (или пока видеокарта не остановится).
            self.present_fences.pending.push((self.swapchain, f));
            Some([f])
        } else {
            None
        };
        let mut fence_info = vk::SwapchainPresentFenceInfoEXT::default();
        if let Some(f) = &present_fence {
            fence_info = fence_info.fences(f);
            present = present.push_next(&mut fence_info);
        }
        // SAFETY: изображение получено из этого swapchain и отправлено на рисование выше.
        match unsafe {
            self.swapchain_loader
                .queue_present(self.ctx.queue, &present)
        } {
            Ok(false) => {}
            Ok(true) | Err(vk::Result::ERROR_OUT_OF_DATE_KHR) => self.needs_recreate = true,
            Err(e) => {
                return Err(GpuError::Vulkan {
                    what: "показ кадра",
                    result: e,
                });
            }
        }

        self.frame_number += 1;
        self.frame_index = (self.frame_number % FRAMES_IN_FLIGHT as u64) as usize;
        Ok(FrameStatus::Presented)
    }

    fn create_frames(&mut self) -> Result<(), GpuError> {
        let device = &self.ctx.device;
        for _ in 0..FRAMES_IN_FLIGHT {
            // Кладём кадр с пустыми дескрипторами сразу: если дальше будет ошибка,
            // Drop уберёт то, что успели создать.
            self.frames.push(FrameSync {
                pool: vk::CommandPool::null(),
                cmd: vk::CommandBuffer::null(),
                image_available: vk::Semaphore::null(),
                in_flight: vk::Fence::null(),
            });
            let frame = self.frames.last_mut().expect("кадр только что добавлен");
            let pool_info = vk::CommandPoolCreateInfo::default()
                .flags(vk::CommandPoolCreateFlags::TRANSIENT)
                .queue_family_index(self.ctx.queue_family);
            // SAFETY: простые объекты устройства; уничтожаются в Drop.
            unsafe {
                frame.pool = device
                    .create_command_pool(&pool_info, None)
                    .ctx("командный пул")?;
                let alloc = vk::CommandBufferAllocateInfo::default()
                    .command_pool(frame.pool)
                    .level(vk::CommandBufferLevel::PRIMARY)
                    .command_buffer_count(1);
                frame.cmd = device
                    .allocate_command_buffers(&alloc)
                    .ctx("командный буфер")?[0];
                frame.image_available = device
                    .create_semaphore(&vk::SemaphoreCreateInfo::default(), None)
                    .ctx("семафор")?;
                frame.in_flight = device
                    .create_fence(
                        &vk::FenceCreateInfo::default().flags(vk::FenceCreateFlags::SIGNALED),
                        None,
                    )
                    .ctx("забор")?;
            }
        }
        Ok(())
    }

    /// Пересоздаёт swapchain под текущий размер окна. `false`, если окно свёрнуто.
    fn recreate_swapchain(&mut self, size: [u32; 2]) -> Result<bool, GpuError> {
        let pd = self.ctx.physical;
        // SAFETY: поверхность и видеокарта из одного экземпляра.
        let (caps, formats, modes) = unsafe {
            (
                self.surface_loader
                    .get_physical_device_surface_capabilities(pd, self.surface)
                    .ctx("свойства поверхности")?,
                self.surface_loader
                    .get_physical_device_surface_formats(pd, self.surface)
                    .ctx("форматы поверхности")?,
                self.surface_loader
                    .get_physical_device_surface_present_modes(pd, self.surface)
                    .ctx("режимы показа")?,
            )
        };
        let extent = choose_extent(&caps, size);
        // Копирование из картинок окна нужно только для снимков кадра.
        self.snapshot_supported = caps
            .supported_usage_flags
            .contains(vk::ImageUsageFlags::TRANSFER_SRC);
        // Копирование в них — для окна просмотра (кадр сцены в части окна).
        self.copy_to_window = caps
            .supported_usage_flags
            .contains(vk::ImageUsageFlags::TRANSFER_DST);
        let mut usage = vk::ImageUsageFlags::COLOR_ATTACHMENT;
        if self.snapshot_supported {
            usage |= vk::ImageUsageFlags::TRANSFER_SRC;
        }
        if self.copy_to_window {
            usage |= vk::ImageUsageFlags::TRANSFER_DST;
        }
        if extent.width == 0 || extent.height == 0 {
            return Ok(false);
        }
        let format = choose_format(&formats);
        let present_mode = choose_present_mode(&modes, self.vsync);
        let mut image_count = caps.min_image_count + 1;
        if caps.max_image_count != 0 {
            image_count = image_count.min(caps.max_image_count);
        }

        // Видеокарту не останавливаем: старый swapchain отдаём в новый как old_swapchain,
        // а удаляем его, когда сработают заборы всех его показов (см. collect_retired).
        // Так при растягивании окна кадры не ждут полной остановки видеокарты.
        let old = self.swapchain;
        let info = vk::SwapchainCreateInfoKHR::default()
            .surface(self.surface)
            .min_image_count(image_count)
            .image_format(format.format)
            .image_color_space(format.color_space)
            .image_extent(extent)
            .image_array_layers(1)
            .image_usage(usage)
            .image_sharing_mode(vk::SharingMode::EXCLUSIVE)
            .pre_transform(caps.current_transform)
            .composite_alpha(vk::CompositeAlphaFlagsKHR::OPAQUE)
            .present_mode(present_mode)
            .clipped(true)
            .old_swapchain(old);
        // SAFETY: параметры взяты из возможностей поверхности.
        let swapchain = unsafe { self.swapchain_loader.create_swapchain(&info, None) }
            .ctx("создание swapchain")?;

        if old != vk::SwapchainKHR::null() {
            self.retired.push(Retired {
                swapchain: old,
                views: std::mem::take(&mut self.views),
                semaphores: std::mem::take(&mut self.render_finished),
                frame: self.frame_number,
            });
            if !self.ctx.present_fences {
                // Без заборов показа нельзя узнать, что старые кадры показаны: ждём видеокарту.
                // SAFETY: простое ожидание устройства.
                unsafe { self.ctx.device.device_wait_idle() }.ctx("ожидание видеокарты")?;
                self.destroy_all_retired();
            }
        }
        self.images.clear();
        self.swapchain = swapchain;
        self.format = format;
        self.extent = extent;
        self.present_mode = present_mode;

        let device = &self.ctx.device;
        // SAFETY: swapchain только что создан.
        self.images = unsafe { self.swapchain_loader.get_swapchain_images(swapchain) }
            .ctx("изображения swapchain")?;
        for &image in &self.images {
            let view_info = vk::ImageViewCreateInfo::default()
                .image(image)
                .view_type(vk::ImageViewType::TYPE_2D)
                .format(format.format)
                .subresource_range(color_range());
            // SAFETY: изображение принадлежит swapchain этого устройства.
            unsafe {
                self.views.push(
                    device
                        .create_image_view(&view_info, None)
                        .ctx("вид изображения")?,
                );
                self.render_finished.push(
                    device
                        .create_semaphore(&vk::SemaphoreCreateInfo::default(), None)
                        .ctx("семафор показа")?,
                );
            }
        }

        if let Some(res) = self.resources.as_mut() {
            match self.demo.as_mut() {
                Some(demo) => {
                    if demo.output_format() != format.format {
                        // Редкий случай (окно перенесли на другой монитор): конвейер вывода
                        // пересобирается, старый может ещё использоваться, поэтому ждём.
                        // SAFETY: простое ожидание устройства.
                        unsafe { self.ctx.device.device_wait_idle() }.ctx("ожидание видеокарты")?;
                        demo.set_format(&self.ctx, res, &self.shaders, format.format)?;
                        if let Some(ui) = self.ui.as_mut() {
                            ui.set_format(&self.ctx, res, &self.shaders, format.format)?;
                        }
                        if let Some(ui) = self.game_ui.as_mut() {
                            ui.set_format(&self.ctx, res, &self.shaders, format.format)?;
                        }
                    }
                }
                None => {
                    self.demo = Some(Demo::new(
                        &self.ctx,
                        res,
                        &self.shaders,
                        format.format,
                        FRAMES_IN_FLIGHT,
                        &self.files,
                    )?);
                    // Новый кадр: настройки применятся все в начале рисования.
                    self.applied = None;
                    self.ui = Some(UiRenderer::new(
                        &self.ctx,
                        res,
                        &self.shaders,
                        format.format,
                        FRAMES_IN_FLIGHT,
                    )?);
                    self.game_ui = Some(GameUiRenderer::new(
                        &self.ctx,
                        res,
                        &self.shaders,
                        format.format,
                        FRAMES_IN_FLIGHT,
                    )?);
                }
            }
        }

        self.needs_recreate = false;
        tracing::debug!("swapchain: {}×{}", extent.width, extent.height);
        Ok(true)
    }

    /// Удаляет старые swapchain, все показы которых закончились. `completed`: последний
    /// кадр, который видеокарта точно закончила.
    fn collect_retired(&mut self, completed: Option<u64>) -> Result<(), GpuError> {
        // Заборы собираем каждый кадр, иначе они копились бы, пока окно не меняет размер.
        self.present_fences.collect(&self.ctx.device)?;
        if self.retired.is_empty() {
            return Ok(());
        }
        let oldest = self.retired.iter().map(|r| r.frame).min().unwrap_or(0);
        if self.frame_number.saturating_sub(oldest) > RETIRE_TIMEOUT_FRAMES {
            tracing::warn!("Старый swapchain долго не освобождается, жду видеокарту");
            // SAFETY: простое ожидание устройства.
            unsafe { self.ctx.device.device_wait_idle() }.ctx("ожидание видеокарты")?;
            self.destroy_all_retired();
            return Ok(());
        }
        let mut i = 0;
        while i < self.retired.len() {
            let r = &self.retired[i];
            // Нужны оба условия: показы его картинок закончены (сработали их заборы), и
            // закончен кадр r.frame, первый после него. Кадры, рисовавшие в старые картинки,
            // все раньше r.frame; ждём ещё один кадр сверху, чтобы и показ последнего из них,
            // стоявший в очереди перед кадром r.frame, точно считался завершённым.
            let frames_done = completed.is_some_and(|c| c >= r.frame);
            if !frames_done || self.present_fences.busy(r.swapchain) {
                i += 1;
                continue;
            }
            let r = self.retired.swap_remove(i);
            // SAFETY: кадры и показы со старыми объектами закончены (проверено выше), а новые
            // кадры в этот swapchain больше не рисуются.
            unsafe { destroy_retired(&self.ctx.device, &self.swapchain_loader, r) };
        }
        Ok(())
    }

    /// Удаляет все старые swapchain. Вызывать, когда видеокарта простаивает.
    fn destroy_all_retired(&mut self) {
        let device = &self.ctx.device;
        for r in self.retired.drain(..) {
            let fences = &mut self.present_fences;
            fences.pending.retain(|&(s, f)| {
                if s != r.swapchain {
                    return true;
                }
                // Видеокарта простаивает: забор либо сработал, либо уже не сработает
                // никогда. Сбрасываем и возвращаем в оборот.
                // SAFETY: забор этого устройства, его никто не ждёт.
                if unsafe { device.reset_fences(&[f]) }.is_ok() {
                    fences.free.push(f);
                } else {
                    // SAFETY: см. выше.
                    unsafe { device.destroy_fence(f, None) };
                }
                false
            });
            // SAFETY: видеокарта простаивает (условие функции).
            unsafe { destroy_retired(device, &self.swapchain_loader, r) };
        }
    }

    /// # Safety
    /// Видеокарта не использует виды изображений и семафоры показа.
    unsafe fn destroy_swapchain_objects(&mut self) {
        let device = &self.ctx.device;
        // SAFETY: условия описаны в контракте функции.
        unsafe {
            for view in self.views.drain(..) {
                device.destroy_image_view(view, None);
            }
            for sem in self.render_finished.drain(..) {
                device.destroy_semaphore(sem, None);
            }
        }
        self.images.clear();
    }
}

impl Drop for WindowRenderer {
    fn drop(&mut self) {
        // SAFETY: сначала ждём видеокарту, потом уничтожаем объекты в обратном порядке.
        // Пустые (null) дескрипторы Vulkan разрешает передавать в destroy-функции.
        unsafe {
            let _ = self.ctx.device.device_wait_idle();
            self.destroy_all_retired();
            self.present_fences.destroy(&self.ctx.device);
            self.destroy_swapchain_objects();
            self.transients.destroy(&self.ctx);
            if let Some(mut timer) = self.timer.take() {
                timer.destroy(&self.ctx);
            }
            let device = &self.ctx.device;
            if let Some(demo) = self.demo.take() {
                demo.destroy(&self.ctx);
            }
            if let Some(ui) = self.ui.take() {
                ui.destroy(&self.ctx);
            }
            if let Some(ui) = self.game_ui.take() {
                ui.destroy(&self.ctx);
            }
            self.ui_textures.clear();
            if let Some(res) = self.resources.take() {
                res.destroy(&self.ctx);
            }
            for frame in self.frames.drain(..) {
                device.destroy_fence(frame.in_flight, None);
                device.destroy_semaphore(frame.image_available, None);
                device.destroy_command_pool(frame.pool, None);
            }
            self.swapchain_loader
                .destroy_swapchain(self.swapchain, None);
            self.surface_loader.destroy_surface(self.surface, None);
        }
        // Дальше Rust сам уничтожит ctx (устройство и экземпляр), а затем отпустит окно.
    }
}

/// Окно просмотра внутри окна `size`: обрезано по окну, `None` — пустое.
fn view_rect_in(rect: [u32; 4], size: [u32; 2]) -> Option<[u32; 4]> {
    let [x, y, w, h] = rect;
    let (x, y) = (x.min(size[0]), y.min(size[1]));
    let w = w.min(size[0] - x);
    let h = h.min(size[1] - y);
    (w > 0 && h > 0).then_some([x, y, w, h])
}

/// Проход «фон вместо сцены»: кадр сцены заливается ровным цветом `color` (редактор
/// экранов интерфейса рисует экран без уровня позади).
fn add_backdrop_pass(graph: &mut RenderGraph<'_>, scene: ImageHandle, color: [f32; 4]) {
    graph.add_pass(
        "фон вместо сцены",
        &[(scene, Access::TransferDst)],
        move |p| {
            let range = vk::ImageSubresourceRange::default()
                .aspect_mask(vk::ImageAspectFlags::COLOR)
                .level_count(1)
                .layer_count(1);
            // SAFETY: граф перевёл кадр сцены в раскладку записи копии.
            unsafe {
                p.device.cmd_clear_color_image(
                    p.cmd,
                    p.image(scene),
                    vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                    &vk::ClearColorValue { float32: color },
                    &[range],
                );
            }
        },
    );
}

/// Проход «в окно просмотра»: окно заливается фоном, кадр сцены `scene` копируется в
/// прямоугольник `rect`. Панели рисуются поверх уже после.
fn add_view_pass(
    graph: &mut RenderGraph<'_>,
    scene: ImageHandle,
    target: ImageHandle,
    rect: [u32; 4],
) {
    graph.add_pass(
        "в окно просмотра",
        &[(scene, Access::TransferSrc), (target, Access::TransferDst)],
        move |p| {
            let layers = vk::ImageSubresourceLayers::default()
                .aspect_mask(vk::ImageAspectFlags::COLOR)
                .layer_count(1);
            let range = vk::ImageSubresourceRange::default()
                .aspect_mask(vk::ImageAspectFlags::COLOR)
                .level_count(1)
                .layer_count(1);
            let region = vk::ImageCopy::default()
                .src_subresource(layers)
                .dst_subresource(layers)
                .dst_offset(vk::Offset3D {
                    x: rect[0] as i32,
                    y: rect[1] as i32,
                    z: 0,
                })
                .extent(vk::Extent3D {
                    width: rect[2],
                    height: rect[3],
                    depth: 1,
                });
            let black = vk::ClearColorValue {
                float32: [0.0, 0.0, 0.0, 1.0],
            };
            let barrier = [vk::ImageMemoryBarrier2::default()
                .image(p.image(target))
                .subresource_range(range)
                .old_layout(vk::ImageLayout::TRANSFER_DST_OPTIMAL)
                .new_layout(vk::ImageLayout::TRANSFER_DST_OPTIMAL)
                .src_stage_mask(vk::PipelineStageFlags2::CLEAR)
                .src_access_mask(vk::AccessFlags2::TRANSFER_WRITE)
                .dst_stage_mask(vk::PipelineStageFlags2::COPY)
                .dst_access_mask(vk::AccessFlags2::TRANSFER_WRITE)
                .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)];
            // SAFETY: граф перевёл кадр сцены в раскладку чтения копии, картинку окна — в
            // раскладку записи; прямоугольник обрезан по окну и равен размеру кадра сцены.
            unsafe {
                p.device.cmd_clear_color_image(
                    p.cmd,
                    p.image(target),
                    vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                    &black,
                    &[range],
                );
                p.device.cmd_pipeline_barrier2(
                    p.cmd,
                    &vk::DependencyInfo::default().image_memory_barriers(&barrier),
                );
                p.device.cmd_copy_image(
                    p.cmd,
                    p.image(scene),
                    vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
                    p.image(target),
                    vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                    &[region],
                );
            }
        },
    );
}

/// Проход «снимок»: копирует готовую картинку окна в `buffer`, доступный процессору.
fn add_snapshot_pass(graph: &mut RenderGraph<'_>, target: ImageHandle, buffer: vk::Buffer) {
    graph.add_pass("снимок", &[(target, Access::TransferSrc)], move |p| {
        let extent = p.extent(target);
        let region = vk::BufferImageCopy::default()
            .image_subresource(
                vk::ImageSubresourceLayers::default()
                    .aspect_mask(vk::ImageAspectFlags::COLOR)
                    .layer_count(1),
            )
            .image_extent(vk::Extent3D {
                width: extent.width,
                height: extent.height,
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
        // SAFETY: граф перевёл картинку окна в раскладку копирования; буфер живёт, пока
        // кадр не закончен (его удаляют только после чтения).
        unsafe {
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
        }
    });
}

/// Уничтожает объекты старого swapchain.
///
/// # Safety
/// Ни видеокарта, ни показ кадров их больше не используют.
unsafe fn destroy_retired(device: &ash::Device, loader: &khr::swapchain::Device, r: Retired) {
    // SAFETY: условие функции.
    unsafe {
        for v in r.views {
            device.destroy_image_view(v, None);
        }
        for s in r.semaphores {
            device.destroy_semaphore(s, None);
        }
        loader.destroy_swapchain(r.swapchain, None);
    }
}

/// sRGB-формат, чтобы видеокарта сама переводила линейный цвет в цвет экрана.
fn choose_format(formats: &[vk::SurfaceFormatKHR]) -> vk::SurfaceFormatKHR {
    let preferred = [vk::Format::B8G8R8A8_SRGB, vk::Format::R8G8B8A8_SRGB];
    for want in preferred {
        if let Some(f) = formats
            .iter()
            .find(|f| f.format == want && f.color_space == vk::ColorSpaceKHR::SRGB_NONLINEAR)
        {
            return *f;
        }
    }
    formats.first().copied().unwrap_or_default()
}

fn choose_present_mode(modes: &[vk::PresentModeKHR], vsync: bool) -> vk::PresentModeKHR {
    if vsync {
        return vk::PresentModeKHR::FIFO;
    }
    [vk::PresentModeKHR::MAILBOX, vk::PresentModeKHR::IMMEDIATE]
        .into_iter()
        .find(|m| modes.contains(m))
        .unwrap_or(vk::PresentModeKHR::FIFO)
}

fn choose_extent(caps: &vk::SurfaceCapabilitiesKHR, size: [u32; 2]) -> vk::Extent2D {
    if caps.current_extent.width != u32::MAX {
        return caps.current_extent;
    }
    vk::Extent2D {
        width: size[0].clamp(caps.min_image_extent.width, caps.max_image_extent.width),
        height: size[1].clamp(caps.min_image_extent.height, caps.max_image_extent.height),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefers_srgb_format() {
        let formats = [
            vk::SurfaceFormatKHR {
                format: vk::Format::B8G8R8A8_UNORM,
                color_space: vk::ColorSpaceKHR::SRGB_NONLINEAR,
            },
            vk::SurfaceFormatKHR {
                format: vk::Format::B8G8R8A8_SRGB,
                color_space: vk::ColorSpaceKHR::SRGB_NONLINEAR,
            },
        ];
        assert_eq!(choose_format(&formats).format, vk::Format::B8G8R8A8_SRGB);
        assert_eq!(
            choose_format(&formats[..1]).format,
            vk::Format::B8G8R8A8_UNORM
        );
    }

    #[test]
    fn present_modes() {
        use vk::PresentModeKHR as M;
        let all = [M::FIFO, M::MAILBOX, M::IMMEDIATE];
        assert_eq!(choose_present_mode(&all, true), M::FIFO);
        assert_eq!(choose_present_mode(&all, false), M::MAILBOX);
        assert_eq!(
            choose_present_mode(&[M::FIFO, M::IMMEDIATE], false),
            M::IMMEDIATE
        );
        assert_eq!(choose_present_mode(&[M::FIFO], false), M::FIFO);
    }

    #[test]
    fn view_rect_is_clipped_to_the_window() {
        assert_eq!(
            view_rect_in([10, 20, 300, 200], [1920, 1080]),
            Some([10, 20, 300, 200])
        );
        assert_eq!(
            view_rect_in([1800, 1000, 300, 200], [1920, 1080]),
            Some([1800, 1000, 120, 80])
        );
        assert_eq!(view_rect_in([2000, 0, 300, 200], [1920, 1080]), None);
        assert_eq!(view_rect_in([0, 0, 0, 200], [1920, 1080]), None);
    }

    #[test]
    fn extent_follows_surface_or_window() {
        let mut caps = vk::SurfaceCapabilitiesKHR {
            current_extent: vk::Extent2D {
                width: 800,
                height: 600,
            },
            min_image_extent: vk::Extent2D {
                width: 1,
                height: 1,
            },
            max_image_extent: vk::Extent2D {
                width: 4096,
                height: 4096,
            },
            ..Default::default()
        };
        assert_eq!(choose_extent(&caps, [1, 1]).width, 800);
        caps.current_extent.width = u32::MAX;
        let e = choose_extent(&caps, [1920, 9000]);
        assert_eq!((e.width, e.height), (1920, 4096));
    }
}
