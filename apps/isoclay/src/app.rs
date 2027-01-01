//! Окно IsoClay: движок рисует подставку с моделью в окне просмотра, egui — панели
//! вокруг.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use reyvec_app::for_editor::GameHost;
use reyvec_app::{AppError, DemoScene, GpuOptions};
use reyvec_gpu::{FrameStatus, RendererOptions, UiFrame, UserFiles, WindowRenderer};
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::window::{Window, WindowId};

use reyvec_shape_doc::bridge::{Lock, TakeError};

use crate::import::{self, Job, PackView};
use crate::mesh::MeshView;
use crate::model::Model;
use crate::stand;
use crate::ui::{Action, After, Info, Ui};
use crate::view::Orbit;
use crate::work::{self, WorkView};

/// Новую сцену подставки шлём не чаще (перетаскивание ползунка — десятки правок в секунду).
const RESEND_EVERY: Duration = Duration::from_millis(40);

pub struct Config {
    pub gpu: GpuOptions,
    pub vsync: bool,
    pub model: Option<PathBuf>,
    /// Где искать модели для «Открыть».
    pub roots: Vec<PathBuf>,
    /// Сразу показать сетку треугольной модели и играть анимацию с этим именем.
    pub wire: bool,
    pub play: Option<String>,
    pub max_seconds: Option<f64>,
    pub snapshot: Option<PathBuf>,
    pub snapshot_after: f64,
}

struct IsoClay {
    config: Config,
    window: Option<Arc<Window>>,
    renderer: Option<WindowRenderer>,
    game: GameHost,
    egui_ctx: egui::Context,
    egui_state: Option<egui_winit::State>,
    ui: Ui,
    model: Option<Model>,
    /// Треугольная модель; тогда `model` нет.
    mesh: Option<MeshView>,
    /// Модель другого формата переводится в `.glb`; номер — если она из пака.
    job: Option<(Job<MeshView>, Option<usize>)>,
    /// Замок открытой модели (С.3а): «Формы» видят, что её правят здесь, и смотрят
    /// черновик. Нет — замок не записался (папка только для чтения), правка идёт и так.
    lock: Option<Lock>,
    orbit: Orbit,
    start: Instant,
    /// Когда рисовался прошлый кадр (для времени анимации).
    last_frame: Instant,
    sent_at: Instant,
    /// Последнее сообщение для полосы внизу (ошибка или нет).
    message: Option<(bool, String)>,
    frames: u64,
    snapshot_requested: bool,
    error: Option<AppError>,
    /// Отклик лепки (С.2ж). Нет звуковой карты — молчит.
    audio: reyvec_audio::Audio,
}

pub fn run(config: Config) -> Result<(), AppError> {
    let event_loop = EventLoop::new().map_err(|e| AppError::Window(e.to_string()))?;
    event_loop.set_control_flow(ControlFlow::Poll);
    let mut ui = Ui::default();
    ui.roots = config.roots.clone();
    let first = config.model.clone();
    if first.is_none() {
        ui.show_open();
    }
    let orbit = Orbit::fit(glam::Vec3::new(0.0, 0.5, 0.0), 0.6);
    let mut app = IsoClay {
        config,
        window: None,
        renderer: None,
        game: GameHost::new(),
        egui_ctx: egui::Context::default(),
        egui_state: None,
        ui,
        model: None,
        mesh: None,
        job: None,
        lock: None,
        orbit,
        start: Instant::now(),
        last_frame: Instant::now(),
        sent_at: Instant::now() - RESEND_EVERY,
        message: None,
        frames: 0,
        snapshot_requested: false,
        error: None,
        audio: reyvec_audio::Audio::new(false),
    };
    if let Some(path) = first {
        app.open(path);
        if let Some(m) = &app.model {
            app.orbit = Orbit::fit(m.at.center, m.at.radius);
        }
    }
    event_loop
        .run_app(&mut app)
        .map_err(|e| AppError::Window(e.to_string()))?;
    match app.error {
        Some(e) => Err(e),
        None => Ok(()),
    }
}

impl IsoClay {
    fn title(&self) -> String {
        match &self.model {
            Some(m) => format!(
                "{}{} — IsoClay — {}",
                m.name(),
                if m.doc.dirty { " •" } else { "" },
                reyvec_app::engine_title()
            ),
            None => match &self.mesh {
                Some(m) => format!(
                    "{}{} — IsoClay — {}",
                    m.title(),
                    if m.dirty() { " •" } else { "" },
                    reyvec_app::engine_title()
                ),
                None => format!("IsoClay — {}", reyvec_app::engine_title()),
            },
        }
    }

    fn create_window(&mut self, event_loop: &ActiveEventLoop) -> Result<(), AppError> {
        let attributes = Window::default_attributes()
            .with_title(self.title())
            .with_inner_size(LogicalSize::new(1600.0, 900.0))
            .with_min_inner_size(LogicalSize::new(960.0, 600.0))
            .with_maximized(true);
        let window = Arc::new(
            event_loop
                .create_window(attributes)
                .map_err(|e| AppError::Window(e.to_string()))?,
        );
        let size = window.inner_size();
        let mut renderer = WindowRenderer::new(
            window.clone(),
            [size.width, size.height],
            &RendererOptions {
                gpu: self.config.gpu.clone(),
                vsync: self.config.vsync,
                hot_reload: false,
                files: UserFiles::default(),
            },
        )?;
        self.game.start(&mut renderer, &UserFiles::default());
        let msaa = renderer.msaa_default();
        renderer.set_msaa(msaa);
        renderer.set_scene(DemoScene::Space);
        // Края лучами — самый дорогой проход на подставке: сглаживаем по картинке.
        renderer.settings_mut().post_aa = true;
        tracing::info!(
            "IsoClay открыт: {}×{}, {}, видеокарта {}",
            size.width,
            size.height,
            renderer.present_mode_name(),
            renderer.adapter().name
        );
        self.egui_ctx.set_fonts(reyvec_app::for_editor::fonts());
        // Тема — дизайн-система редактора (общий крейт `reyvec-tool-theme`).
        reyvec_tool_theme::theme::apply(&self.egui_ctx, reyvec_app::for_editor::HEADING_FONT);
        self.egui_state = Some(egui_winit::State::new(
            self.egui_ctx.clone(),
            egui::ViewportId::ROOT,
            &window,
            Some(window.scale_factor() as f32),
            Some(winit::window::Theme::Dark),
            Some(4096),
        ));
        self.renderer = Some(renderer);
        self.window = Some(window);
        if let Some(m) = &mut self.model {
            m.changed = true;
        }
        if let Some(m) = &mut self.mesh {
            m.changed = true;
        }
        Ok(())
    }

    /// Поставить треугольную модель на подставку. Не открылась — остаётся прежняя.
    fn show_mesh(&mut self, mesh: Result<MeshView, String>) {
        match mesh {
            Ok(mut m) => {
                tracing::info!(
                    "Треугольная модель {}: треугольников {}, материалов {}, анимаций {}",
                    m.title(),
                    m.triangle_count(),
                    m.materials.len(),
                    m.clips.len()
                );
                self.orbit = match self.frames {
                    // Модель из командной строки: вид выбираем сами.
                    0 => Orbit::fit(m.at.center, m.at.radius),
                    _ => self.orbit.refit(m.at.center, m.at.radius),
                };
                // Просьбы командной строки — только первой модели.
                m.wire = std::mem::take(&mut self.config.wire);
                if let Some(name) = self.config.play.take() {
                    match m.clips.iter().position(|c| c.0 == name) {
                        Some(k) => m.play(Some(k)),
                        None => tracing::warn!("В модели нет анимации «{name}»"),
                    }
                }
                self.message = None;
                self.model = None;
                self.lock = None;
                self.ui.close_model();
                self.mesh = Some(m);
            }
            Err(e) => {
                tracing::warn!("{e}");
                self.message = Some((true, e));
            }
        }
    }

    fn open(&mut self, path: PathBuf) {
        if import::is_pack(&path) {
            self.ui.pack = Some(PackView::open(&path));
            return;
        }
        if work::is_work(&path) {
            match WorkView::open(&path) {
                Ok(w) => {
                    self.ui.work = Some(w);
                    self.ui.pack = None;
                }
                Err(e) => {
                    tracing::warn!("{e}");
                    self.message = Some((true, e));
                }
            }
            return;
        }
        // Прошлую модель, которая ещё переводится, больше не ждём.
        self.job = None;
        if crate::mesh::is_mesh(&path) || import::is_import(&path) {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            self.message = Some((false, format!("читаю {name}…")));
            // Модель из рабочей папки пака: рядом показываем и саму папку.
            let folder = path.ancestors().skip(1);
            let folder = folder.map(|d| d.join(reyvec_mesh_import::folder::FILE));
            if self.ui.work.is_none()
                && let Some(file) = folder.into_iter().find(|f| f.is_file())
            {
                self.ui.work = WorkView::open(&file).ok();
            }
            self.job = Some((import::file_job(path), None));
            return;
        }
        // Та же модель ещё раз: свой замок отпускается, чтобы взяться заново.
        if self.lock.as_ref().is_some_and(|l| l.model() == path) {
            self.lock = None;
        }
        let lock = match Lock::take(&path, "IsoClay") {
            Ok(lock) => Some(lock),
            Err(TakeError::Busy(b)) => {
                let text = format!(
                    "{}: {b} — сначала закройте её там",
                    path.file_name().unwrap_or_default().to_string_lossy()
                );
                tracing::warn!("{text}");
                self.message = Some((true, text));
                return;
            }
            Err(TakeError::Io(e)) => {
                tracing::warn!("Замок модели не записан ({e}): «Формы» не узнают о правке");
                None
            }
        };
        match Model::open(&path) {
            Ok(m) => {
                tracing::info!(
                    "Модель {}: правок {}, {}",
                    path.display(),
                    m.doc.edits().len(),
                    m.cost.text()
                );
                self.orbit = self.orbit.refit(m.at.center, m.at.radius);
                self.ui.selected = m.doc.edits().first().map(|e| e.id);
                self.message = None;
                self.model = Some(m);
                self.mesh = None;
                self.lock = lock;
            }
            Err(e) => {
                tracing::warn!("{e}");
                self.message = Some((true, e));
            }
        }
    }

    fn open_packed(&mut self, index: usize) {
        if let Some(job) = self.ui.pack.as_ref().and_then(|p| p.model_job(index)) {
            self.message = Some((false, "читаю модель из пака…".into()));
            self.job = Some((job, Some(index)));
        }
    }

    /// Дела в других потоках: пак распаковался, модель перевелась.
    fn poll_jobs(&mut self) {
        match self.ui.pack.as_mut().map(PackView::poll) {
            // Подставка пуста — сразу показываем первую модель пака.
            Some(Ok(true)) if self.model.is_none() && self.mesh.is_none() => self.open_packed(0),
            Some(Err(e)) => {
                tracing::warn!("{e}");
                self.message = Some((true, e));
                self.ui.pack = None;
            }
            _ => {}
        }
        if let Some(Err(e)) = self.ui.work.as_mut().map(WorkView::poll) {
            tracing::warn!("{e}");
            self.message = Some((true, e));
            self.ui.work = None;
        }
        let Some(mesh) = self.job.as_ref().and_then(|j| j.0.poll()) else {
            return;
        };
        let index = self.job.take().and_then(|j| j.1);
        if self.dirty() {
            // Пока модель читалась, у открытой появились правки: не теряем их.
            let text = "есть несохранённые правки: сохраните их и откройте модель ещё раз";
            self.message = Some((true, text.into()));
            return;
        }
        if let (Ok(_), Some(p)) = (&mesh, &mut self.ui.pack) {
            p.shown = index;
        }
        self.show_mesh(mesh);
    }

    /// Открыть другую модель; у этой несохранённые правки — сначала вопрос.
    fn switch_to(&mut self, path: PathBuf) {
        // Пак и рабочая папка только показывают список: открытую модель они не закрывают.
        let list = import::is_pack(&path) || work::is_work(&path);
        if !list && self.dirty() {
            self.ui.ask = Some(After::Open(path));
        } else {
            self.open(path);
        }
    }

    /// Новая модель с одним шаром: файл в папке `isoclay` первой папки моделей.
    fn new_model(&mut self) {
        let base = import::project(&self.config.roots)
            .cloned()
            .unwrap_or_else(|| {
                std::env::current_dir()
                    .unwrap_or_default()
                    .join("scenes")
                    .join("3d")
                    .join("models")
            });
        match crate::model::create_new(&base.join("isoclay")) {
            Ok(path) => {
                self.open(path);
                if let Some(m) = &self.model {
                    self.orbit = Orbit::fit(m.at.center, m.at.radius.max(0.6));
                }
            }
            Err(e) => {
                tracing::error!("{e}");
                self.message = Some((true, e));
            }
        }
    }

    /// Записать модель. `false` — не записалось (тогда закрывать или открывать другую
    /// нельзя: правки пропадут).
    fn save(&mut self) -> bool {
        if let Some(m) = &mut self.mesh {
            let done = match m.origin {
                Some(_) => import::save(m, &self.config.roots),
                None => m.write(),
            };
            return self.saved(done);
        }
        let Some(m) = &mut self.model else {
            return true;
        };
        match m.save() {
            Ok(()) => {
                // Файл модели снова самый свежий: черновик не нужен.
                if let Some(lock) = &mut self.lock {
                    lock.clear_live();
                }
                tracing::info!("Записано: {}", m.path.display());
                self.message = Some((false, format!("записано: {}", m.name())));
                true
            }
            Err(e) => {
                tracing::error!("{e}");
                self.message = Some((true, e));
                false
            }
        }
    }

    /// Треугольная модель записалась (или нет): сказать об этом.
    fn saved(&mut self, done: Result<PathBuf, String>) -> bool {
        let ok = done.is_ok();
        self.message = Some(match done {
            Ok(p) => {
                tracing::info!("Записано: {}", p.display());
                (false, format!("сохранено: {}", p.display()))
            }
            Err(e) => {
                tracing::error!("{e}");
                (true, e)
            }
        });
        if let Some(w) = &mut self.ui.work {
            w.refresh();
        }
        ok
    }

    /// Есть ли у открытой модели несохранённые правки.
    fn dirty(&self) -> bool {
        self.model.as_ref().is_some_and(|m| m.doc.dirty)
            || self.mesh.as_ref().is_some_and(MeshView::dirty)
    }

    /// Дать материалу картинку; ошибка — в полосе внизу.
    fn paint(&mut self, key: Option<usize>, file: &std::path::Path) {
        if let Some(Ok(t)) = self.mesh.as_mut().map(|m| m.tools.as_mut()) {
            self.message = t.paint(key, file).err().map(|e| (true, e));
        }
    }

    /// Картинку бросили в окно: она идёт материалу, для которого её выбирают, а если
    /// материал один — ему.
    fn drop_picture(&mut self, file: &std::path::Path) {
        let one = self.mesh.as_ref().and_then(|m| match &m.tools {
            Ok(t) if t.base.materials.len() == 1 => Some(t.base.materials[0].index),
            _ => None,
        });
        match self.ui.picture_for.as_ref().map(|p| p.key).or(one) {
            Some(key) => self.paint(key, file),
            None => {
                let text = "сначала нажмите «Картинка…» у материала, потом перетащите файл";
                self.message = Some((true, text.into()));
            }
        }
    }

    /// Документ поменялся: новая сцена подставки (не чаще [`RESEND_EVERY`]).
    fn send_stand(&mut self) {
        let (Some(m), Some(_)) = (self.model.as_mut(), self.renderer.as_mut()) else {
            return;
        };
        if !m.changed || self.sent_at.elapsed() < RESEND_EVERY {
            return;
        }
        m.changed = false;
        m.refresh(false);
        // Черновик для «Форм» (С.3а): вид до сохранения; вернули как было — не нужен.
        if let Some(lock) = &mut self.lock {
            let done = if m.doc.dirty {
                lock.write_live(&m.doc.text())
            } else {
                lock.clear_live();
                Ok(())
            };
            if let Err(e) = done {
                // Например, «Формы» как раз читают черновик (Windows не даёт заменить
                // открытый файл): попробуем со следующей сценой.
                tracing::warn!("Черновик модели не записан: {e}");
                m.changed = true;
            }
        }
        let text = stand::scene_text(&m.shown(), m.doc.materials(), &m.at);
        self.game.set_space_file_in(&text, Some(m.root()));
        self.sent_at = Instant::now();
    }

    /// Сцена подставки с треугольной моделью: после открытия, другой анимации и нового
    /// сохранения файла.
    fn send_mesh(&mut self) {
        let (Some(m), Some(_)) = (self.mesh.as_mut(), self.renderer.as_mut()) else {
            return;
        };
        match m.reload_if_saved() {
            Some(Ok(())) => {
                self.message = Some((false, format!("файл обновился: {}", m.title())));
            }
            Some(Err(e)) => self.message = Some((true, e)),
            None => {}
        }
        let radius = m.at.radius;
        if let Err(e) = m.poll_tools(self.egui_ctx.input(|i| i.pointer.any_down())) {
            tracing::warn!("{e}");
            self.message = Some((true, e));
        }
        if !m.changed {
            return;
        }
        m.changed = false;
        // Модель заметно выросла или уменьшилась: камера отходит вместе с ней.
        if !(0.7..=1.4).contains(&(m.at.radius / radius)) {
            self.orbit = self.orbit.refit(m.at.center, m.at.radius);
        }
        let play = m.clip.map(|c| m.clips[c].0.as_str());
        let text = stand::mesh_scene_text(&m.name(), m.view_scale, play, &m.at);
        let dir = m.path.parent().map(std::path::Path::to_path_buf);
        self.game.set_space_file_in(&text, dir);
    }

    fn close(&mut self, event_loop: &ActiveEventLoop) {
        event_loop.exit();
    }

    fn redraw(&mut self, event_loop: &ActiveEventLoop) {
        let dt = self.last_frame.elapsed().as_secs_f32();
        self.last_frame = Instant::now();
        if let Some(m) = &mut self.mesh {
            m.tick(dt);
        }
        self.poll_jobs();
        self.send_stand();
        self.send_mesh();
        if let Some(lock) = &mut self.lock
            && let Err(e) = lock.refresh()
        {
            tracing::warn!("Замок модели не обновлён: {e}");
        }
        let (Some(window), Some(state)) = (self.window.clone(), self.egui_state.as_mut()) else {
            return;
        };
        let space_error = self.game.space_error();
        let gpu_ms = self
            .renderer
            .as_ref()
            .and_then(|r| r.gpu_timings())
            .map(|t| t.total_ms as f32);
        let info = Info {
            gpu_ms,
            space_error: space_error.as_deref(),
            message: self.message.as_ref(),
        };
        let input = state.take_egui_input(&window);
        let ui = &mut self.ui;
        let model = &mut self.model;
        let mesh = &mut self.mesh;
        let orbit = &mut self.orbit;
        let mut actions = Vec::new();
        let mut out = self.egui_ctx.run_ui(input, |root| {
            actions = match mesh {
                Some(m) => ui.draw_mesh(root, m, orbit, &info),
                None => ui.draw(root, model.as_mut(), orbit, &info),
            };
        });
        state.handle_platform_output(&window, std::mem::take(&mut out.platform_output));
        self.audio.poll();
        for sound in self.ui.sounds.drain(..) {
            if !self.ui.mute {
                self.audio.play(reyvec_audio::Sound::Clay(sound), -6.0, 0.0);
            }
        }
        for a in actions {
            match a {
                Action::Open(p) => self.switch_to(p),
                Action::Save => {
                    if !self.save() {
                        break;
                    }
                }
                Action::Fit => {
                    if let Some(m) = &self.mesh {
                        self.orbit = self.orbit.refit(m.at.center, m.at.radius);
                    }
                    if let Some(m) = &mut self.model {
                        m.refresh(true);
                        m.changed = true;
                        self.orbit = self.orbit.refit(m.at.center, m.at.radius);
                    }
                }
                Action::Then(After::Quit) => return self.close(event_loop),
                Action::Then(After::Open(p)) => self.open(p),
                Action::Packed(k) if self.dirty() => {
                    self.ui.ask = Some(After::Packed(k));
                }
                Action::Packed(k) | Action::Then(After::Packed(k)) => self.open_packed(k),
                Action::ToProject => {
                    if let Some(m) = &mut self.mesh {
                        let done = import::save(m, &self.config.roots);
                        self.saved(done);
                    }
                }
                Action::Revert => {
                    if let Some(m) = &mut self.mesh {
                        let text = "показан исходный вид: сохраните, чтобы записать его";
                        self.message = Some(match m.revert() {
                            Ok(()) => (false, text.into()),
                            Err(e) => (true, e),
                        });
                    }
                }
                Action::Paint(key, file) => self.paint(key, &file),
                Action::Unfold => {
                    if let Some(p) = self.ui.pack.take()
                        && let Some(pack) = p.pack.clone()
                    {
                        let to = work::place_of(&work::root(), &p.path);
                        self.ui.work = Some(WorkView::start(pack, p.path.clone(), to));
                    }
                }
                Action::New if self.dirty() => {
                    self.ui.ask = Some(After::New);
                }
                Action::New | Action::Then(After::New) => self.new_model(),
            }
        }
        self.send_stand();
        self.send_mesh();
        window.set_title(&self.title());

        let ppp = out.pixels_per_point;
        let view_rect = self.ui.viewport.map(|r| {
            let px = |v: f32| (v * ppp).round().max(0.0) as u32;
            let (x, y) = (px(r.left()), px(r.top()));
            [
                x,
                y,
                px(r.right()).saturating_sub(x).max(1),
                px(r.bottom()).saturating_sub(y).max(1),
            ]
        });
        let primitives = self.egui_ctx.tessellate(out.shapes, ppp);
        let ui_frame = UiFrame {
            primitives,
            textures_delta: out.textures_delta,
            pixels_per_point: ppp,
        };
        let Some(renderer) = self.renderer.as_mut() else {
            return;
        };
        renderer.set_view_rect(view_rect);
        renderer.set_space_camera(self.orbit.camera());
        if let Some(path) = &self.config.snapshot
            && !self.snapshot_requested
            && self.start.elapsed().as_secs_f64() >= self.config.snapshot_after
        {
            self.snapshot_requested = true;
            if !renderer.request_snapshot() {
                tracing::error!(
                    "Эта видеокарта не умеет копировать картинку окна: снимка {} не будет",
                    path.display()
                );
                self.error = Some(AppError::Window("снимок окна не поддерживается".into()));
                return self.close(event_loop);
            }
        }
        let size = window.inner_size();
        // Подставка стоит на месте; время идёт только у анимации треугольной модели.
        let time = self.mesh.as_ref().map_or(0.0, |m| m.clock);
        let world = self.game.feed(renderer, time);
        match renderer.render([size.width, size.height], time, world, Some(ui_frame)) {
            Ok(FrameStatus::Presented) => self.frames += 1,
            Ok(FrameStatus::Skipped) => {}
            Err(e) => {
                tracing::error!("Кадр не нарисован: {e}");
                self.error = Some(e.into());
                return self.close(event_loop);
            }
        }
        if let (Some(path), Some(image)) = (self.config.snapshot.clone(), renderer.take_snapshot())
        {
            match reyvec_app::snapshot::save_png(&path, &image) {
                Ok(()) => tracing::info!(
                    "Снимок IsoClay {}×{} сохранён: {}",
                    image.width,
                    image.height,
                    path.display()
                ),
                Err(e) => {
                    tracing::error!("Снимок не сохранён: {e}");
                    self.error = Some(AppError::Window(e.to_string()));
                }
            }
            return self.close(event_loop);
        }
        if self
            .config
            .max_seconds
            .is_some_and(|s| self.start.elapsed().as_secs_f64() >= s)
        {
            tracing::info!("Прошло {} кадров, закрываю IsoClay", self.frames);
            self.close(event_loop);
        }
    }
}

impl ApplicationHandler for IsoClay {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        if let Err(e) = self.create_window(event_loop) {
            tracing::error!("Окно IsoClay не открылось: {e}");
            self.error = Some(e);
            event_loop.exit();
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        if let (Some(state), Some(window)) = (self.egui_state.as_mut(), &self.window) {
            let _ = state.on_window_event(window, &event);
        }
        match event {
            WindowEvent::CloseRequested => {
                if self.dirty() {
                    self.ui.ask = Some(After::Quit);
                } else {
                    self.close(event_loop);
                }
            }
            WindowEvent::RedrawRequested => self.redraw(event_loop),
            WindowEvent::Resized(_) => {
                if let Some(r) = &mut self.renderer {
                    r.resize();
                }
            }
            WindowEvent::DroppedFile(path) => {
                let ext = path.extension().unwrap_or_default().to_string_lossy();
                let folder = path.join(reyvec_mesh_import::folder::FILE);
                if self.mesh.is_some()
                    && reyvec_mesh_import::picture::EXTS.contains(&&*ext.to_lowercase())
                {
                    self.drop_picture(&path);
                } else if folder.is_file() {
                    self.switch_to(folder);
                } else if crate::model::is_model(&path)
                    || crate::mesh::is_mesh(&path)
                    || import::is_import(&path)
                    || import::is_pack(&path)
                {
                    self.switch_to(path);
                } else {
                    self.message = Some((true, format!("не модель: {}", path.display())));
                }
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, _event_loop: &ActiveEventLoop) {
        if let Some(w) = &self.window {
            w.request_redraw();
        }
    }
}
