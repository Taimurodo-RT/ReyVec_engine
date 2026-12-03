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
    snapshot_pending: Option<PendingSnapshot>,
    snapshot_ready: Option<FrameImage>,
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
            snapshot_pending: None,
            snapshot_ready: None,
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
        Ok(renderer)
    }

    /// Видеокарта, на которой идёт рисование.
    pub fn adapter(&self) -> &AdapterInfo {
        &self.ctx.adapter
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

    /// Как сводить края при MSAA со следующего кадра: `true` как в редакторах (Illustrator,
    /// браузеры), `false` физически точно (в линейном цвете).
    pub fn set_perceptual_edges(&mut self, on: bool) {
        if let Some(demo) = self.demo.as_mut() {
            demo.set_perceptual_edges(on);
        }
    }

    /// Как рисуются залитые векторные фигуры.
    pub fn fill(&self) -> crate::FillMode {
        self.demo.as_ref().map_or_else(Default::default, Demo::fill)
    }

    /// Способ рисования залитых векторных фигур со следующего кадра.
    pub fn set_fill(&mut self, fill: crate::FillMode) {
        if let Some(demo) = self.demo.as_mut() {
            demo.set_fill(fill);
        }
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

    /// Линии фона сцены «свет» по полю из картинки (jump flooding, 4.2), а не точному.
    pub fn set_light_field(&mut self, on: bool) {
        if let Some(demo) = self.demo.as_mut() {
            demo.set_light_field(on);
        }
    }

    /// Свечение и мягкий переход к белому в сцене «лампы и тени» (4.4).
    pub fn glow(&self) -> bool {
        self.demo.as_ref().is_some_and(Demo::glow)
    }

    /// Включает свечение и мягкий переход к белому со следующего кадра.
    pub fn set_glow(&mut self, on: bool) {
        if let Some(demo) = self.demo.as_mut() {
            demo.set_glow(on);
        }
    }

    /// Лёгкий шум при выводе против полос на плавных переходах (4.4).
    pub fn dither(&self) -> bool {
        self.demo.as_ref().is_some_and(Demo::dither)
    }

    /// Включает шум против полос со следующего кадра.
    pub fn set_dither(&mut self, on: bool) {
        if let Some(demo) = self.demo.as_mut() {
            demo.set_dither(on);
        }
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

    /// Новый текст файла сцены для сцены «из файла» (после сохранения файла). Если в нём
    /// ошибка, рисуется прошлая сцена, а ошибка видна в [`WindowRenderer::scene_error`].
    pub fn set_scene_file(&mut self, text: &str) {
        self.files.scene = Some(text.into());
        if let Some(demo) = self.demo.as_mut() {
            demo.set_scene_file(text, self.files.scene_dir.as_deref());
        }
    }

    /// Новый текст файла сцены «3D» (7.5, после сохранения файла). Если в нём ошибка,
    /// рисуется прошлая сцена, а ошибка видна в [`WindowRenderer::space_error`].
    pub fn set_space_file(&mut self, text: &str) {
        self.files.space = Some(text.into());
        if let Some(demo) = self.demo.as_mut() {
            demo.set_space_file(text, self.files.space_dir.as_deref());
        }
    }

    /// Текст сцены «3D» из папки `dir` (там ищутся `models/` и файлы моделей): так
    /// редактор показывает модель формы на подставке (М.2). Ошибка — как у
    /// [`WindowRenderer::set_space_file`].
    pub fn set_space_file_in(&mut self, text: &str, dir: Option<std::path::PathBuf>) {
        self.files.space_dir = dir;
        self.set_space_file(text);
    }

    /// Папка, от которой считаются пути сцены «из файла» (скрипты, картинки): редактор
    /// открывает сцену из другой папки проекта. Действует со следующего
    /// [`WindowRenderer::switch_scene_file`] или [`WindowRenderer::set_scene_file`].
    pub fn set_scene_dir(&mut self, dir: Option<std::path::PathBuf>) {
        self.files.scene_dir = dir;
    }

    /// Другой файл сцены той же папки (N в сцене из файла, 6.13): персонаж встаёт на
    /// место из нового файла.
    pub fn switch_scene_file(&mut self, text: &str) {
        self.files.scene = Some(text.into());
        if let Some(demo) = self.demo.as_mut() {
            demo.switch_scene_file(text, self.files.scene_dir.as_deref());
        }
    }

    /// Мышь для физики (6.13): точка в координатах сцены и держат ли кнопку захвата.
    pub fn physics_pointer(&mut self, at: [f64; 2], held: bool) {
        if let Some(demo) = self.demo.as_mut() {
            demo.physics_pointer(at, held);
        }
    }

    /// Взрыв в точке сцены `at` (6.13).
    pub fn physics_blast(&mut self, at: [f64; 2]) {
        if let Some(demo) = self.demo.as_mut() {
            demo.physics_blast(at);
        }
    }

    /// Взрыв в сцене «3D» перед камерой (9.15). `None` — в сцене нет тел физики.
    pub fn space_blast(&mut self) -> Option<usize> {
        self.demo.as_mut().and_then(|d| d.space_blast())
    }

    /// Человечек в сцене «3D» (9.17): встать или уйти в полёт. `Ok(true)` — ходим.
    pub fn space_walk_toggle(&mut self) -> Result<bool, String> {
        self.demo
            .as_mut()
            .map_or(Ok(false), |d| d.space_walk_toggle())
    }

    /// Куда идёт человечек (м/с вдоль земли) и прыгнуть ли (9.17).
    pub fn space_walk(&mut self, wish: [f32; 3], jump: bool) {
        if let Some(d) = self.demo.as_mut() {
            d.space_walk(wish, jump);
        }
    }

    /// E (9.17б): нажать кнопку, на которую смотрит камера. Имя нажатой кнопки.
    pub fn space_press(&mut self) -> Option<String> {
        self.demo.as_mut().and_then(|d| d.space_press())
    }

    /// Сигналы кнопок и дверей с прошлого вызова (9.17б).
    pub fn space_events(&mut self) -> Vec<reyvec_scene::space_physics::Event3> {
        self.demo
            .as_mut()
            .map(|d| d.space_events())
            .unwrap_or_default()
    }

    /// Отладочный показ сцены «3D» (9.19); ошибка — мир столкновений не построился.
    pub fn space_debug(&mut self) -> Result<reyvec_scene::space_physics::SpaceDebug, String> {
        self.demo
            .as_mut()
            .ok_or_else(|| "сцена не готова".to_string())?
            .space_debug()
    }

    /// Отладочный показ сцены «3D» выключен (10.2): поток логики 3D его не собирает.
    pub fn space_debug_off(&mut self) {
        if let Some(d) = self.demo.as_mut() {
            d.space_debug_off();
        }
    }

    /// Где глаза человечка (9.17); `None` — не ходим.
    pub fn space_walker_eye(&self) -> Option<[f32; 3]> {
        self.demo.as_ref().and_then(|d| d.space_walker_eye())
    }

    /// Числа физики сцены «3D» (9.15), если в ней есть тела.
    pub fn space_physics_stats(&self) -> Option<reyvec_scene::space_physics::SpacePhysicsStats> {
        self.demo.as_ref().and_then(|d| d.space_physics_stats())
    }

    /// Физика сцены из файла для панели (6.13).
    pub fn physics_stats(&self) -> Option<reyvec_scene::game::physics::PhysicsStats> {
        self.demo.as_ref().and_then(Demo::physics_stats)
    }

    /// Земля сцены из файла для панели (10.7).
    pub fn earth_stats(&self) -> Option<reyvec_scene::EarthInfo> {
        self.demo.as_ref().and_then(Demo::earth_stats)
    }

    /// Вода сцены из файла для панели (10.5).
    pub fn water_stats(&self) -> Option<reyvec_scene::WaterInfo> {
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

    /// Действие игрока нажато или отпущено (6.1, сцена «из файла»).
    pub fn game_action(&mut self, action: reyvec_scene::game::Action, down: bool) {
        if let Some(demo) = self.demo.as_mut() {
            demo.game_action(action, down);
        }
    }

    /// Своё действие игры номер `i` нажато или отпущено (9.13в).
    pub fn game_custom(&mut self, i: usize, down: bool) {
        if let Some(demo) = self.demo.as_mut() {
            demo.game_custom(i, down);
        }
    }

    /// Свои действия игры сцены из файла (9.13в); без сцены — пусто.
    pub fn file_actions(&self) -> std::sync::Arc<Vec<reyvec_scene::GameActionDesc>> {
        self.demo
            .as_ref()
            .map(|d| d.file_actions())
            .unwrap_or_default()
    }

    /// Всё отпущено (окно потеряло фокус).
    pub fn release_game_input(&mut self) {
        if let Some(demo) = self.demo.as_mut() {
            demo.release_game_input();
        }
    }

    /// Пауза игры (6.10б, открыто меню).
    pub fn set_game_paused(&mut self, on: bool) {
        if let Some(demo) = self.demo.as_mut() {
            demo.set_game_paused(on);
        }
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

    /// Новые события игры с прошлого вызова: по ним играет звук.
    pub fn take_game_events(&mut self) -> Vec<reyvec_scene::GameEvent> {
        self.demo
            .as_mut()
            .map(Demo::take_game_events)
            .unwrap_or_default()
    }

    /// Включает фонтан частиц для замера.
    pub fn set_fountain(&mut self, on: bool) {
        if let Some(demo) = self.demo.as_mut() {
            demo.set_fountain(on);
        }
    }

    /// Персонаж игрока и задержки ввода.
    pub fn player_stats(&self) -> Option<crate::PlayerStats> {
        self.demo.as_ref().and_then(Demo::player_stats)
    }

    /// Поток логики сцены из файла (для консоли разработчика, 6.11).
    pub fn scene_logic(&self) -> Option<&reyvec_scene::SceneLogic> {
        self.demo.as_ref().and_then(Demo::scene_logic)
    }

    /// Твёрдое сцены из файла в рисуемом кадре.
    pub fn file_solids(&self) -> &[reyvec_scene::game::Collider] {
        self.demo.as_ref().map_or(&[], Demo::file_solids)
    }

    /// Точка уровня на экране, x, y от -1 до 1 (y вверх): как её показывает нынешний
    /// вид, плоский или 2.5D (И.9).
    pub fn level_point(&self, at: [f32; 2], aspect: f32) -> Option<[f32; 2]> {
        self.demo.as_ref()?.level_point(at, aspect)
    }

    /// Цели и враги сцены из файла в рисуемом кадре (И.9).
    pub fn file_targets(&self) -> &[reyvec_scene::TargetView] {
        self.demo.as_ref().map_or(&[], Demo::file_targets)
    }

    /// Скрипты сцены из файла (6.9).
    pub fn script_info(&self) -> Option<reyvec_scene::ScriptInfo> {
        self.demo.as_ref().and_then(Demo::script_info)
    }

    /// Логика сцены из файла: сколько шагов сделано и среднее время шага, мс.
    pub fn logic_stats(&self) -> Option<(u64, f64)> {
        self.demo.as_ref().and_then(Demo::logic_stats)
    }

    /// Ошибка в последнем сохранении файла сцены.
    pub fn scene_error(&self) -> Option<String> {
        self.demo
            .as_ref()
            .and_then(|d| d.scene_error().map(ToOwned::to_owned))
    }

    /// Ошибка в последнем сохранении файла сцены «3D».
    pub fn space_error(&self) -> Option<String> {
        self.demo
            .as_ref()
            .and_then(|d| d.space_error().map(ToOwned::to_owned))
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

    /// Считать ли значки над моделями сцены «3D» (И.9б) со следующего кадра.
    pub fn set_space_marks(&mut self, on: bool) {
        if let Some(d) = self.demo.as_mut() {
            d.set_space_marks(on);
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

    /// Включает или выключает запечённое поле сцены «3D» со следующего кадра.
    pub fn set_space_field(&mut self, on: bool) {
        if let Some(demo) = self.demo.as_mut() {
            demo.set_space_field(on);
        }
    }

    /// Затенение в углах из поля (7.10г): включено ли и можно ли.
    pub fn space_ao_field(&self) -> (bool, bool) {
        self.demo
            .as_ref()
            .map_or((false, false), Demo::space_ao_field)
    }

    /// Дальние пробы затенения в углах берут число поля вместо расчёта форм.
    pub fn set_space_ao_field(&mut self, on: bool) {
        if let Some(demo) = self.demo.as_mut() {
            demo.set_space_ao_field(on);
        }
    }

    /// Включает или выключает сглаживание краёв форм сцены «3D» со следующего кадра.
    pub fn set_space_smooth(&mut self, on: bool) {
        if let Some(demo) = self.demo.as_mut() {
            demo.set_space_smooth(on);
        }
    }

    /// Режим 3D «треугольники» (8.20б).
    pub fn space_triangles(&self) -> bool {
        self.demo.as_ref().is_some_and(|d| d.space_triangles())
    }

    /// Включает и выключает режим «треугольники» со следующего кадра.
    pub fn set_space_triangles(&mut self, on: bool) {
        if let Some(demo) = self.demo.as_mut() {
            demo.set_space_triangles(on);
        }
    }

    /// Сглаживание 3D по картинке вместо лучей краёв (8.12а).
    pub fn post_aa(&self) -> bool {
        self.demo.as_ref().is_some_and(|d| d.post_aa())
    }

    /// Включает и выключает сглаживание 3D по картинке со следующего кадра.
    pub fn set_post_aa(&mut self, on: bool) {
        if let Some(demo) = self.demo.as_mut() {
            demo.set_post_aa(on);
        }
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

    /// Выбирает, что проход «края 3D» пропускает для замера (со следующего кадра).
    pub fn set_edge_probe(&mut self, probe: crate::EdgeProbe) {
        if let Some(demo) = self.demo.as_mut() {
            demo.set_edge_probe(probe);
        }
    }

    /// Складки без доп. лучей в «краях 3D» (8.2).
    pub fn edge_creases(&self) -> bool {
        self.demo.as_ref().is_none_or(|d| d.edge_creases())
    }

    /// Включает и выключает складки без доп. лучей.
    pub fn set_edge_creases(&mut self, on: bool) {
        if let Some(demo) = self.demo.as_mut() {
            demo.set_edge_creases(on);
        }
    }

    /// Точные тени краёв только у границы тени (8.2б).
    pub fn edge_shadow_reuse(&self) -> bool {
        self.demo.as_ref().is_none_or(|d| d.edge_shadow_reuse())
    }

    /// Включает и выключает 8.2б.
    pub fn set_edge_shadow_reuse(&mut self, on: bool) {
        if let Some(demo) = self.demo.as_mut() {
            demo.set_edge_shadow_reuse(on);
        }
    }

    /// Края: два луча вдали (8.11б).
    pub fn edge_far(&self) -> bool {
        self.demo.as_ref().is_some_and(|d| d.edge_far())
    }

    /// Включает и выключает 8.11б.
    pub fn set_edge_far(&mut self, on: bool) {
        if let Some(demo) = self.demo.as_mut() {
            demo.set_edge_far(on);
        }
    }

    /// Тени моделей от кирпичей поля (8.15): включено ли.
    pub fn brick_shadows(&self) -> bool {
        self.demo.as_ref().is_none_or(|d| !d.plane_shadows())
    }

    /// Включает тени моделей от кирпичей поля (выключено — от плоскостей граней).
    pub fn set_brick_shadows(&mut self, on: bool) {
        if let Some(demo) = self.demo.as_mut() {
            demo.set_plane_shadows(!on);
        }
    }

    /// Длинный шаг в пустоте (7.18д4): включён ли.
    pub fn space_free(&self) -> bool {
        self.demo.as_ref().is_none_or(|d| d.space_free())
    }

    /// Включает или выключает длинный шаг в пустоте со следующего кадра.
    pub fn set_space_free(&mut self, on: bool) {
        if let Some(demo) = self.demo.as_mut() {
            demo.set_space_free(on);
        }
    }

    /// Тени через RT-ядра (опыт Р1): `None` — видеокарта не умеет, иначе включены ли.
    pub fn space_rt(&self) -> Option<bool> {
        self.demo.as_ref().and_then(|d| d.space_rt())
    }

    /// Включает или выключает тени через RT-ядра со следующего кадра.
    pub fn set_space_rt(&mut self, on: bool) {
        if let Some(demo) = self.demo.as_mut() {
            demo.set_space_rt(on);
        }
    }

    /// Замер фильтра на тензорных ядрах (опыт Р4): включён ли, размер картинки (номер в
    /// [`crate::BENCH_SIZES`]) и есть ли тензорные ядра.
    pub fn tensor_bench(&self) -> (bool, usize, bool) {
        self.demo
            .as_ref()
            .map_or((false, 0, false), |d| d.tensor_bench())
    }

    /// Включает или выключает замер фильтра и выбирает размер картинки.
    pub fn set_tensor_bench(&mut self, on: bool, size: usize) {
        if let Some(demo) = self.demo.as_mut() {
            demo.set_tensor_bench(on, size);
        }
    }

    /// Тени из прошлого кадра, пока камера стоит (опыт Р3): включены ли.
    pub fn shadow_reuse(&self) -> bool {
        self.demo.as_ref().is_some_and(|d| d.shadow_reuse())
    }

    /// Включает или выключает тени из прошлого кадра со следующего кадра.
    pub fn set_shadow_reuse(&mut self, on: bool) {
        if let Some(demo) = self.demo.as_mut() {
            demo.set_shadow_reuse(on);
        }
    }

    /// Кэш солнца (опыт Р2): `None` — не умеет, иначе включён ли.
    pub fn sun_cache(&self) -> Option<bool> {
        self.demo.as_ref().and_then(|d| d.sun_cache())
    }

    /// Включает или выключает кэш солнца со следующего кадра.
    pub fn set_sun_cache(&mut self, on: bool) {
        if let Some(demo) = self.demo.as_mut() {
            demo.set_sun_cache(on);
        }
    }

    /// Сетка отсева по плотным коробкам предметов (8.8а): включена ли.
    pub fn space_boxes(&self) -> bool {
        self.demo.as_ref().is_none_or(|d| d.space_boxes())
    }

    /// Сетка отсева по коробкам (`true`) или по шарам, как до 8.8а, со следующего кадра.
    pub fn set_space_boxes(&mut self, on: bool) {
        if let Some(demo) = self.demo.as_mut() {
            demo.set_space_boxes(on);
        }
    }

    /// Отражения у блестящих материалов сцены «3D» (Л1): включены ли.
    pub fn reflections(&self) -> bool {
        self.demo.as_ref().is_none_or(|d| d.reflections())
    }

    /// Включает и выключает отражения (Л1).
    pub fn set_reflections(&mut self, on: bool) {
        if let Some(demo) = self.demo.as_mut() {
            demo.set_reflections(on);
        }
    }

    /// Эталон 3D (трассировка путей с накоплением): включён ли.
    pub fn path_ref(&self) -> bool {
        self.demo.as_ref().is_some_and(|d| d.path_ref())
    }

    /// Включает и выключает эталон 3D.
    pub fn set_path_ref(&mut self, on: bool) {
        if let Some(demo) = self.demo.as_mut() {
            demo.set_path_ref(on);
        }
    }

    /// Режим «качество» (трассировка путей каждый кадр): включён ли.
    pub fn path_live(&self) -> bool {
        self.demo.as_ref().is_some_and(|d| d.path_live())
    }

    /// Включает и выключает режим «качество».
    pub fn set_path_live(&mut self, on: bool) {
        if let Some(demo) = self.demo.as_mut() {
            demo.set_path_live(on);
        }
    }

    /// ReSTIR GI режима «качество»: включён ли.
    pub fn path_gi(&self) -> bool {
        self.demo.as_ref().is_none_or(|d| d.path_gi())
    }

    /// Включает и выключает ReSTIR GI режима «качество».
    pub fn set_path_gi(&mut self, on: bool) {
        if let Some(demo) = self.demo.as_mut() {
            demo.set_path_gi(on);
        }
    }

    /// ReSTIR GI: новый отскок у одного пикселя из 4 за кадр.
    pub fn path_gi_quarter(&self) -> bool {
        self.demo.as_ref().is_none_or(|d| d.path_gi_quarter())
    }

    /// Включает и выключает отскок ReSTIR GI у одного пикселя из 4.
    pub fn set_path_gi_quarter(&mut self, on: bool) {
        if let Some(demo) = self.demo.as_mut() {
            demo.set_path_gi_quarter(on);
        }
    }

    /// Кэш света режима «качество»: включён ли.
    pub fn path_cache(&self) -> bool {
        self.demo.as_ref().is_none_or(|d| d.path_cache())
    }

    /// Включает и выключает кэш света режима «качество».
    pub fn set_path_cache(&mut self, on: bool) {
        if let Some(demo) = self.demo.as_mut() {
            demo.set_path_cache(on);
        }
    }

    /// Шумодав режима «качество»: включён ли.
    pub fn path_denoise(&self) -> bool {
        self.demo.as_ref().is_none_or(|d| d.path_denoise())
    }

    /// Включает и выключает шумодав режима «качество».
    pub fn set_path_denoise(&mut self, on: bool) {
        if let Some(demo) = self.demo.as_mut() {
            demo.set_path_denoise(on);
        }
    }

    /// ReSTIR DI в режиме «качество»: включён ли.
    pub fn path_restir(&self) -> bool {
        self.demo.as_ref().is_none_or(|d| d.path_restir())
    }

    /// Включает и выключает ReSTIR DI.
    pub fn set_path_restir(&mut self, on: bool) {
        if let Some(demo) = self.demo.as_mut() {
            demo.set_path_restir(on);
        }
    }

    /// Сколько кадров накопил эталон 3D; `None` — выключен.
    pub fn path_samples(&self) -> Option<u32> {
        self.demo.as_ref().and_then(|d| d.path_samples())
    }

    /// Размытые отражения шероховатых материалов (Л2): включены ли.
    pub fn glossy(&self) -> bool {
        self.demo.as_ref().is_none_or(|d| d.glossy())
    }

    /// Включает и выключает размытые отражения (Л2).
    pub fn set_glossy(&mut self, on: bool) {
        if let Some(demo) = self.demo.as_mut() {
            demo.set_glossy(on);
        }
    }

    /// Шаг луча отсеивает предметы и по коробке (М.1в): включено ли.
    pub fn space_object_boxes(&self) -> bool {
        self.demo.as_ref().is_none_or(|d| d.space_object_boxes())
    }

    /// Коробки предметов в шаге луча (`true`) или только шары, как до М.1в.
    pub fn set_space_object_boxes(&mut self, on: bool) {
        if let Some(demo) = self.demo.as_mut() {
            demo.set_space_object_boxes(on);
        }
    }

    /// Включает или выключает счётчики лучей 3D со следующего кадра (при первом включении
    /// собираются шейдеры со счётчиками). Ошибка пишется в журнал, счётчики остаются
    /// выключенными.
    pub fn set_space_counters(&mut self, on: bool) {
        if let (Some(demo), Some(res)) = (self.demo.as_mut(), self.resources.as_ref())
            && let Err(e) = demo.set_space_counters(&self.ctx, res, &self.shaders, on)
        {
            tracing::error!("счётчики лучей 3D не включились: {e}");
        }
    }

    /// Выдавливание через поле слоя в сцене «3D» (опыт 7.18б): включено ли и есть ли в
    /// кадре фигуры, которые подменяются.
    pub fn space_extrude_field(&self) -> (bool, bool) {
        self.demo
            .as_ref()
            .map_or((false, false), Demo::space_extrude_field)
    }

    /// Включает или выключает выдавливание через поле слоя со следующего кадра.
    pub fn set_space_extrude_field(&mut self, on: bool) {
        if let Some(demo) = self.demo.as_mut() {
            demo.set_space_extrude_field(on);
        }
    }

    /// 2.5D-вид уровня из файла (7.9): включён ли.
    pub fn level_view(&self) -> bool {
        self.demo.as_ref().is_some_and(Demo::level_view)
    }

    /// Включает или выключает 2.5D-вид уровня со следующего кадра. Игра не меняется.
    pub fn set_level_view(&mut self, on: bool) {
        if let Some(demo) = self.demo.as_mut() {
            demo.set_level_view(on);
        }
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

    /// Меняет способ рисования 2.5D-вида со следующего кадра.
    pub fn set_level_render(&mut self, render: crate::LevelRender) {
        if let Some(demo) = self.demo.as_mut() {
            demo.set_level_render(render);
        }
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

    /// Меняет разрешение сцены «3D» со следующего кадра.
    pub fn set_space_scale(&mut self, scale: crate::SpaceScale) {
        if let Some(demo) = self.demo.as_mut() {
            demo.set_space_scale(scale);
        }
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

    /// Готовый снимок кадра, если он есть (каждый снимок отдаётся один раз).
    pub fn take_snapshot(&mut self) -> Option<FrameImage> {
        self.snapshot_ready.take()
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
    pub fn render(
        &mut self,
        size: [u32; 2],
        time: f32,
        ui: Option<UiFrame>,
    ) -> Result<FrameStatus, GpuError> {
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
        if self
            .snapshot_pending
            .as_ref()
            .is_some_and(|p| p.slot == self.frame_index)
            && let (Some(p), Some(res)) = (self.snapshot_pending.take(), self.resources.as_mut())
        {
            // Кадр со снимком закончен (его забор дождались выше): читаем пиксели.
            let len = (p.width * p.height * 4) as usize;
            if let Some(mut rgba) = res.read_buffer(p.buffer, len) {
                if p.bgra {
                    for px in rgba.chunks_exact_mut(4) {
                        px.swap(0, 2);
                    }
                }
                self.snapshot_ready = Some(FrameImage {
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
                demo.update(&self.ctx, res, time)?;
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
                && !self.demo.as_ref().is_some_and(|d| d.loading_busy());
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
                    )
                });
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
                let snapshot = if self.snapshot_requested
                    && self.snapshot_pending.is_none()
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
                    self.snapshot_pending = Some(PendingSnapshot {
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
                    if let Some(demo) = self.demo.as_mut() {
                        demo.use_threads();
                    }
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
