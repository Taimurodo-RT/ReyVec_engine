//! Миниатюры моделей и сцен 3D для проводника «Ассетов» (Э.3); картинок, рисунков, звука,
//! шрифтов и сеток — в [`media`] (А.2).
//!
//! Модель снимается «общим видом» (сверху-сбоку, как на подставке) лучами на процессоре в
//! своём потоке: картинка 256×256 и сглаживание четырьмя лучами на точку. Плиткам
//! проводника идёт уменьшенная вдвое копия (так края не рябят), панели сведений — целая. Готовая
//! миниатюра лежит в скрытой папке `.thumbs` проекта рядом со списком файлов, из которых
//! модель собрана (вложенные модели, глина). Снимок обновляется только когда один из этих
//! файлов сохранили позже снимка; пока новый считается, видна старая миниатюра.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Condvar, Mutex};
use std::time::SystemTime;

use glam::Vec3;
use reyvec_sdf::Shape3;
use reyvec_sdf::shape_model::{ModelFile, Resolver};
use reyvec_sdf::shape3d::compile_with;
use reyvec_space::space_file::{MaterialEntry, SpaceFile};

use super::shapes::{child_mut, model_of};

mod flat;
mod media;
mod screen;
pub(crate) use media::font_sample;
pub(crate) use media::has_media_thumb;

/// Сторона миниатюры, пикселей.
pub(crate) const SIZE: u32 = 512;
/// Скрытая папка миниатюр в проекте.
const DIR: &str = ".thumbs";
/// Как часто для видимого файла проверять, не сохранили ли его, секунд.
const CHECK_S: f64 = 2.0;
/// Шагов луча не больше.
const STEPS: usize = 160;

/// Картинка миниатюры: пиксели RGBA подряд.
/// Большой снимок для просмотра (не квадрат, на диск не пишется): sRGB с прозрачностью.
#[derive(Clone, Debug)]
pub(crate) struct Frame {
    pub w: usize,
    pub h: usize,
    pub rgba: Vec<u8>,
}

/// Большой снимок файла для просмотра по пробелу: экран `.rui` 16:9 шириной `long`,
/// сцена 2D целиком длинной стороной `long`. Для других файлов — `None`.
pub(crate) fn big(path: &Path, long: usize) -> Option<Result<Frame, String>> {
    if path
        .extension()
        .is_some_and(|x| x.eq_ignore_ascii_case("rui"))
    {
        return Some(screen::screen_big(path, long));
    }
    if std::fs::read_to_string(path).is_ok_and(|t| t.contains("\"reyvec-scene\"")) {
        return Some(flat::scene_2d_big(path, long));
    }
    None
}

#[derive(Clone, Debug)]
pub(crate) struct Picture {
    pub size: u32,
    pub rgba: Vec<u8>,
}

/// Где лежит миниатюра файла: `.thumbs/<путь от проекта>.png`.
fn thumb_path(project: &Path, file: &Path) -> Option<PathBuf> {
    let rel = file.strip_prefix(project).ok()?;
    let mut p = project.join(DIR).join(rel);
    let name = format!("{}.png", p.file_name()?.to_string_lossy());
    p.set_file_name(name);
    Some(p)
}

/// Файлы, из которых собрана модель (лежат рядом с миниатюрой, по строке на файл).
fn deps_path(thumb: &Path) -> PathBuf {
    thumb.with_extension("deps")
}

fn modified(p: &Path) -> Option<SystemTime> {
    std::fs::metadata(p).and_then(|m| m.modified()).ok()
}

/// Сторона картинки PNG по заголовку (ширина лежит в байтах 16..20).
fn png_side(path: &Path) -> Option<u32> {
    use std::io::Read;
    let mut head = [0u8; 24];
    std::fs::File::open(path).ok()?.read_exact(&mut head).ok()?;
    Some(u32::from_be_bytes([head[16], head[17], head[18], head[19]]))
}

/// Миниатюра свежая: она нужного размера и новее файла и всех, из которых он собран.
fn fresh(file: &Path, thumb: &Path) -> bool {
    let Some(made) = modified(thumb) else {
        return false;
    };
    if png_side(thumb) != Some(SIZE) {
        return false;
    }
    let deps = std::fs::read_to_string(deps_path(thumb)).unwrap_or_default();
    // Записка настроек импорта (А.14) тоже меняет картинку: модель встаёт на ноги.
    std::iter::once(file.to_path_buf())
        .chain(std::iter::once(reyvec_files::import::note_path(file)))
        .chain(deps.lines().filter(|l| !l.is_empty()).map(PathBuf::from))
        .all(|f| modified(&f).is_none_or(|m| m <= made))
}

/// Что снимать: форма целиком, по чему ставить кадр (у сцены — без пола), материалы и
/// файлы, из которых она собрана.
struct Loaded {
    shape: Shape3,
    frame: Option<(Vec3, Vec3)>,
    materials: Vec<MaterialEntry>,
    deps: Vec<PathBuf>,
}

/// Глине нужна картинка видеокарты, иначе программа рисует вместо неё точку. Картинки
/// здесь нет, но процессору она и не нужна: номер-заглушка включает чтение сетки.
fn bricks_on_cpu(shape: &mut Shape3) {
    if let Shape3::Brick { brick } = shape {
        if brick.0.texture().is_none() {
            brick.0.set_texture(0);
        }
        return;
    }
    let mut i = 0;
    while let Some(c) = child_mut(shape, i) {
        bricks_on_cpu(c);
        i += 1;
    }
}

fn load(path: &Path) -> Result<Loaded, String> {
    let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    let parent = path.parent().unwrap_or(Path::new("."));
    // У сцены кадр ставится по предметам без сетки (пол с сеткой огромный).
    let mut framing: Vec<usize> = Vec::new();
    // Рецепт (Фб.1б): форму строит генератор по ручкам из файла.
    if reyvec_sdf::recipe::is_recipe_file(&path.to_string_lossy()) {
        let built = reyvec_sdf::recipe::RecipeFile::parse(&text)?.build()?;
        let mut shape = built.shape;
        bricks_on_cpu(&mut shape);
        return Ok(Loaded {
            shape,
            frame: None,
            materials: built.materials,
            deps: vec![path.to_path_buf()],
        });
    }
    let (mut shape, mut materials, dir) = if let Ok(f) = ModelFile::parse(&text) {
        // Модель из папки `models`: вложенные ссылки считаются от папки над `models`.
        let dir = model_of(path).map_or_else(|| parent.to_path_buf(), |(root, _)| root);
        (f.shape, f.materials, dir)
    } else {
        // Как движок: `Some(…)` можно не писать (камера, герой, тело).
        let f: SpaceFile = ron::Options::default()
            .with_default_extension(ron::extensions::Extensions::IMPLICIT_SOME)
            .from_str(&text)
            .map_err(|e| e.to_string())?;
        let materials = f.materials;
        let shapes = f
            .objects
            .into_iter()
            .enumerate()
            .map(|(k, o)| {
                let index = materials
                    .iter()
                    .position(|m| m.name == o.material)
                    .unwrap_or(0);
                if !materials.get(index).is_some_and(|m| m.grid) {
                    framing.push(k);
                }
                Shape3::Move {
                    at: o.at,
                    turn: o.turn,
                    scale: 1.0,
                    shape: Box::new(o.shape),
                }
                .paint(index as u32)
            })
            .collect();
        let shape = Shape3::Union {
            shapes,
            smooth: 0.0,
        };
        (shape, materials, parent.to_path_buf())
    };
    let mut resolver = Resolver::new(Some(&dir), &mut materials);
    resolver.resolve(&mut shape)?;
    let deps = std::mem::take(&mut resolver.files);
    bricks_on_cpu(&mut shape);
    let frame = match &shape {
        Shape3::Union { shapes, .. } if !framing.is_empty() && framing.len() < shapes.len() => {
            framing
                .iter()
                .filter_map(|&k| shapes.get(k)?.bounds_box())
                .reduce(|(a, b), (c, d)| (a.min(c), b.max(d)))
        }
        _ => None,
    };
    Ok(Loaded {
        shape,
        frame,
        materials,
        deps,
    })
}

/// Снять миниатюру: общий вид сверху-сбоку, прозрачный фон.
pub(crate) fn render(path: &Path) -> Result<(Picture, Vec<PathBuf>), String> {
    // Картинки, рисунки, звук, шрифты и сетки (А.2) — по окончанию файла.
    if let Some(pic) = media::render(path) {
        return pic.map(|p| (p, Vec::new()));
    }
    // Экран интерфейса (А.11) — разложенным под окно 1920×1080.
    if path
        .extension()
        .is_some_and(|x| x.eq_ignore_ascii_case("rui"))
    {
        return screen::screen(path).map(|p| (p, Vec::new()));
    }
    // Сцена 2D (А.11) — схемой фигур.
    if std::fs::read_to_string(path).is_ok_and(|t| t.contains("\"reyvec-scene\"")) {
        return flat::scene_2d(path).map(|p| (p, Vec::new()));
    }
    let Loaded {
        shape,
        frame,
        materials,
        deps,
    } = load(path)?;
    let program = compile_with(&shape, true).map_err(|e| e.to_string())?;
    let (center, radius) = match frame.or(program.bounds_box) {
        Some((lo, hi)) => ((lo + hi) * 0.5, ((hi - lo) * 0.5).length().max(0.05)),
        None => (Vec3::ZERO, 1.0),
    };
    let colors: Vec<Vec3> = materials
        .iter()
        .map(|m| Vec3::from(m.color.linear().unwrap_or([0.6; 3])))
        .collect();
    let clay = Vec3::new(0.62, 0.55, 0.50);
    // Общий вид: как «вид сверху-сбоку» подставки, модель целиком в кадре.
    let dir = Vec3::new(0.55, -0.45, -0.70).normalize();
    let fov = 30f32.to_radians();
    let dist = radius / (fov * 0.5).sin() * 1.02;
    let eye = center - dir * dist;
    let right = dir.cross(Vec3::Y).normalize();
    let up = right.cross(dir);
    let light = Vec3::new(-0.45, 0.85, 0.35).normalize();
    let fill = Vec3::new(0.6, 0.25, -0.5).normalize();
    let half = (fov * 0.5).tan();
    let n = SIZE as usize;
    let far = dist + radius * 2.0;
    let sdf = |p: Vec3| program.distance(p);
    let normal = |p: Vec3| {
        let e = radius * 0.002;
        let k = [
            Vec3::new(1.0, -1.0, -1.0),
            Vec3::new(-1.0, -1.0, 1.0),
            Vec3::new(-1.0, 1.0, -1.0),
            Vec3::new(1.0, 1.0, 1.0),
        ];
        k.iter()
            .map(|&k| k * sdf(p + k * e).0)
            .sum::<Vec3>()
            .normalize_or_zero()
    };
    let mut rgba = vec![0u8; n * n * 4];
    // Четыре луча на точку: края без лесенки.
    let offsets = [(0.25, 0.25), (0.75, 0.25), (0.25, 0.75), (0.75, 0.75)];
    // Строки делятся между ядрами: снимок 512 точек не дольше прежнего 256.
    let threads = std::thread::available_parallelism()
        .map_or(1, |n| n.get())
        .clamp(1, 16);
    let rows = n.div_ceil(threads);
    let shade_row = |y: usize, row: &mut [u8]| {
        for x in 0..n {
            let mut sum = Vec3::ZERO;
            let mut cover = 0.0;
            for (ox, oy) in offsets {
                let u = ((x as f32 + ox) / n as f32 * 2.0 - 1.0) * half;
                let v = (1.0 - (y as f32 + oy) / n as f32 * 2.0) * half;
                let ray = (dir + right * u + up * v).normalize();
                let mut t = (dist - radius * 1.1).max(0.0);
                let mut hit = None;
                for _ in 0..STEPS {
                    let p = eye + ray * t;
                    let (d, m) = sdf(p);
                    if d < radius * 0.0015 {
                        hit = Some((p, m));
                        break;
                    }
                    t += d.max(radius * 0.0005);
                    if t > far {
                        break;
                    }
                }
                let Some((p, m)) = hit else {
                    continue;
                };
                let nrm = normal(p);
                let base = colors.get(m as usize).copied().unwrap_or(clay);
                let key = nrm.dot(light).max(0.0);
                let back = nrm.dot(fill).max(0.0) * 0.35;
                let sky = 0.25 + 0.15 * nrm.y.max(0.0);
                // Край к камере чуть светлее: форма читается на тёмной плитке.
                let rim = (1.0 + nrm.dot(ray)).clamp(0.0, 1.0).powi(3) * 0.25;
                sum += base * (key * 0.95 + back + sky) + Vec3::splat(rim);
                cover += 1.0;
            }
            if cover == 0.0 {
                continue;
            }
            let c = sum / cover;
            let a = cover / offsets.len() as f32;
            let i = x * 4;
            let srgb = |v: f32| (v.clamp(0.0, 1.0).powf(1.0 / 2.2) * 255.0).round() as u8;
            row[i..i + 4].copy_from_slice(&[srgb(c.x), srgb(c.y), srgb(c.z), (a * 255.0) as u8]);
        }
    };
    std::thread::scope(|scope| {
        for (k, chunk) in rgba.chunks_mut(rows * n * 4).enumerate() {
            let shade_row = &shade_row;
            scope.spawn(move || {
                for (j, row) in chunk.chunks_mut(n * 4).enumerate() {
                    shade_row(k * rows + j, row);
                }
            });
        }
    });
    let mut deps = deps;
    deps.retain(|d| d != path);
    Ok((Picture { size: SIZE, rgba }, deps))
}

fn save(thumb: &Path, pic: &Picture, deps: &[PathBuf]) -> Result<(), String> {
    if let Some(dir) = thumb.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let file = std::fs::File::create(thumb).map_err(|e| e.to_string())?;
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), pic.size, pic.size);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let mut w = enc.write_header().map_err(|e| e.to_string())?;
    w.write_image_data(&pic.rgba).map_err(|e| e.to_string())?;
    w.finish().map_err(|e| e.to_string())?;
    let list: String = deps.iter().map(|d| format!("{}\n", d.display())).collect();
    std::fs::write(deps_path(thumb), list).map_err(|e| e.to_string())
}

/// Копия вдвое меньше: каждые 2×2 точки в одну, цвет с учётом прозрачности.
fn half(pic: &Picture) -> Picture {
    let n = pic.size as usize;
    let h = (n / 2).max(1);
    let mut rgba = vec![0u8; h * h * 4];
    for y in 0..h {
        for x in 0..h {
            let mut c = [0f32; 3];
            let mut a = 0f32;
            for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                let (sx, sy) = ((2 * x + dx).min(n - 1), (2 * y + dy).min(n - 1));
                let i = (sy * n + sx) * 4;
                let pa = f32::from(pic.rgba[i + 3]) / 255.0;
                for (k, ck) in c.iter_mut().enumerate() {
                    *ck += f32::from(pic.rgba[i + k]) * pa;
                }
                a += pa;
            }
            let i = (y * h + x) * 4;
            if a > 0.0 {
                for (k, ck) in c.iter().enumerate() {
                    rgba[i + k] = (ck / a).round() as u8;
                }
            }
            rgba[i + 3] = (a / 4.0 * 255.0).round() as u8;
        }
    }
    Picture {
        size: h as u32,
        rgba,
    }
}

fn read_png(path: &Path) -> Option<Picture> {
    let file = std::fs::File::open(path).ok()?;
    let mut dec = png::Decoder::new(std::io::BufReader::new(file));
    dec.set_transformations(png::Transformations::EXPAND);
    let mut reader = dec.read_info().ok()?;
    let mut buf = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;
    if info.color_type != png::ColorType::Rgba || info.width != info.height {
        return None;
    }
    buf.truncate(info.buffer_size());
    Some(Picture {
        size: info.width,
        rgba: buf,
    })
}

/// Работа для потока: прочитать готовую миниатюру или снять новую.
enum Job {
    /// Прочитать с диска (свежая или старая, пока считается новая).
    Read(PathBuf, PathBuf),
    /// Снять заново и записать.
    Render(PathBuf, PathBuf),
}

/// Очередь работ потока миниатюр. Чтения готовых картинок идут первыми (они быстрые), а
/// снимки — с конца: последним просили то, что видно сейчас. Раньше очередь шла по порядку,
/// и в свежем проекте модели `.glb` ждали 20–45 с, пока снимутся ~60 сцен, которые
/// попросили раньше (находка проверки на 5080).
#[derive(Default)]
struct Queue {
    state: Mutex<(Vec<Job>, Vec<Job>, bool)>,
    ready: Condvar,
}

impl Queue {
    fn push(&self, job: Job) {
        let Ok(mut st) = self.state.lock() else {
            return;
        };
        match job {
            Job::Read(..) => st.0.push(job),
            Job::Render(..) => st.1.push(job),
        }
        self.ready.notify_one();
    }

    /// Следующая работа; `None` — очередь закрыта (редактор закрыл проект).
    fn pop(&self) -> Option<Job> {
        let mut st = self.state.lock().ok()?;
        loop {
            if st.2 {
                return None;
            }
            if !st.0.is_empty() {
                return Some(st.0.remove(0));
            }
            if let Some(job) = st.1.pop() {
                return Some(job);
            }
            st = self.ready.wait(st).ok()?;
        }
    }

    fn close(&self) {
        if let Ok(mut st) = self.state.lock() {
            st.2 = true;
        }
        self.ready.notify_all();
    }
}

/// Сколько миниатюр держать в видеокарте (у каждой две картинки). Папка с тысячами
/// рисунков (значки Phosphor) без предела копила картинки до потолка видеокарты (3840
/// текстур), и редактор падал. Сверх предела выбрасываются давно не показанные.
const MAX_KEPT: usize = 600;

/// Миниатюры проводника: просит поток снять или прочитать, отдаёт готовые текстуры.
pub(crate) struct Thumbs {
    project: Option<PathBuf>,
    jobs: Arc<Queue>,
    done: Receiver<(PathBuf, Option<Picture>)>,
    /// Готовые текстуры: целая (панель сведений) и вдвое меньше (плитки), и кадр, когда
    /// миниатюру последний раз показывали.
    textures: HashMap<PathBuf, (egui::TextureHandle, egui::TextureHandle, u64)>,
    /// Номер кадра проводника (растёт в [`Thumbs::poll`]).
    tick: u64,
    /// Уже попросили у потока.
    asked: HashSet<PathBuf>,
    /// Когда последний раз смотрели, не сохранили ли файл.
    checked: HashMap<PathBuf, f64>,
}

impl Thumbs {
    pub(crate) fn new(project: Option<&Path>) -> Self {
        let jobs = Arc::new(Queue::default());
        let rx = Arc::clone(&jobs);
        let (tx, done) = channel();
        // Один поток на все миниатюры: редактор не тормозит, процессор не занят целиком.
        let spawned = std::thread::Builder::new()
            .name("миниатюры".into())
            .spawn(move || {
                while let Some(job) = rx.pop() {
                    let (file, pic) = match job {
                        Job::Read(file, thumb) => {
                            let pic = read_png(&thumb);
                            (file, pic)
                        }
                        Job::Render(file, thumb) => match render(&file) {
                            Ok((pic, deps)) => {
                                if let Err(e) = save(&thumb, &pic, &deps) {
                                    tracing::warn!(
                                        "Миниатюра «{}» не записалась: {e}",
                                        thumb.display()
                                    );
                                }
                                (file, Some(pic))
                            }
                            Err(e) => {
                                tracing::debug!("Миниатюра «{}» не снята: {e}", file.display());
                                (file, None)
                            }
                        },
                    };
                    if tx.send((file, pic)).is_err() {
                        break;
                    }
                }
            });
        if let Err(e) = spawned {
            tracing::warn!("Поток миниатюр не запустился: {e}");
        }
        Self {
            project: project.map(Path::to_path_buf),
            jobs,
            done,
            textures: HashMap::new(),
            tick: 0,
            asked: HashSet::new(),
            checked: HashMap::new(),
        }
    }

    /// Забрать готовые картинки из потока.
    pub(crate) fn poll(&mut self, ctx: &egui::Context) {
        self.tick += 1;
        if self.textures.len() > MAX_KEPT {
            self.forget_oldest();
        }
        while let Ok((file, pic)) = self.done.try_recv() {
            self.asked.remove(&file);
            if let Some(pic) = pic {
                let load = |pic: &Picture, what: &str| {
                    let side = pic.size as usize;
                    let image = egui::ColorImage::from_rgba_unmultiplied([side, side], &pic.rgba);
                    let name = format!("миниатюра {what} {}", file.display());
                    ctx.load_texture(name, image, egui::TextureOptions::LINEAR)
                };
                let full = load(&pic, "целая");
                let small = load(&half(&pic), "малая");
                self.textures.insert(file, (full, small, self.tick));
                ctx.request_repaint();
            }
        }
    }

    /// Миниатюра файла, если она есть; заодно просит снять новую, если файл сохранили.
    /// `big`: целая картинка для крупного показа, иначе уменьшенная для плиток.
    pub(crate) fn get(&mut self, file: &Path, now: f64, big: bool) -> Option<egui::TextureId> {
        let project = self.project.as_ref()?;
        let tick = self.tick;
        let have = self.textures.get_mut(file).map(|(full, small, seen)| {
            *seen = tick;
            if big { full.id() } else { small.id() }
        });
        let due = self.checked.get(file).is_none_or(|t| now - t > CHECK_S);
        if due && !self.asked.contains(file) {
            self.checked.insert(file.to_path_buf(), now);
            if let Some(thumb) = thumb_path(project, file) {
                let is_fresh = fresh(file, &thumb);
                let job = if !is_fresh {
                    // Пока снимается новая, видна старая (если она была).
                    if have.is_none() && thumb.is_file() {
                        self.jobs.push(Job::Read(file.to_path_buf(), thumb.clone()));
                    }
                    Some(Job::Render(file.to_path_buf(), thumb))
                } else if have.is_none() {
                    Some(Job::Read(file.to_path_buf(), thumb))
                } else {
                    None
                };
                if let Some(job) = job {
                    self.asked.insert(file.to_path_buf());
                    self.jobs.push(job);
                }
            }
        }
        have
    }

    /// Поменялось то, что видно на миниатюре, а не сам файл (записка настроек): снять
    /// заново при следующем показе.
    pub(crate) fn stale(&mut self, file: &Path) {
        if let Some(thumb) = self.project.as_ref().and_then(|p| thumb_path(p, file)) {
            let _ = std::fs::remove_file(thumb);
        }
        self.checked.remove(file);
    }

    /// Выбрасывает четверть миниатюр, которые дольше всех не показывали (кроме видимых
    /// в последних кадрах). Их картинки остаются на диске и читаются снова, если папку
    /// откроют опять.
    fn forget_oldest(&mut self) {
        let mut old: Vec<(PathBuf, u64)> = self
            .textures
            .iter()
            .filter(|(_, (_, _, seen))| seen + 2 < self.tick)
            .map(|(f, (_, _, seen))| (f.clone(), *seen))
            .collect();
        old.sort_by_key(|(_, seen)| *seen);
        for (f, _) in old.into_iter().take(MAX_KEPT / 4) {
            self.textures.remove(&f);
            self.checked.remove(&f);
        }
    }

    /// Сколько миниатюр сейчас в видеокарте (для теста предела).
    #[cfg(test)]
    pub(crate) fn kept(&self) -> usize {
        self.textures.len()
    }

    /// Файл переименовали или перенесли: старую картинку забыть.
    pub(crate) fn forget(&mut self) {
        self.textures.clear();
        self.checked.clear();
    }
}

impl Drop for Thumbs {
    /// Поток миниатюр заканчивается вместе с проводником.
    fn drop(&mut self) {
        self.jobs.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
    }

    /// Стеллаж склада снимается: модель в середине кадра, по краям пусто.
    #[test]
    fn rack_thumbnail_has_model_in_middle() {
        let file = project().join("scenes/3d/models/склад/стеллаж.rshape");
        let (pic, _) = render(&file).unwrap();
        let n = pic.size as usize;
        let alpha = |x: usize, y: usize| pic.rgba[(y * n + x) * 4 + 3];
        assert_eq!(alpha(0, 0), 0, "угол пустой");
        let covered = (0..n * n).filter(|i| pic.rgba[i * 4 + 3] > 0).count();
        assert!(covered > n * n / 10, "модель видна: {covered} точек");
        assert!(alpha(n / 2, n / 2) > 0 || covered > n * n / 4);
    }

    /// Рецепт (Фб.1б) снимается как модель: форму строит генератор по ручкам.
    #[test]
    fn recipe_thumbnail_builds_the_fence() {
        let file = project().join("scenes/3d/models/фабрика/забор-белый.rrecipe");
        let (pic, deps) = render(&file).unwrap();
        let covered = pic.rgba.chunks(4).filter(|c| c[3] > 0).count();
        assert!(covered > 1000, "забор виден: {covered} точек");
        assert!(deps.is_empty(), "{deps:?}");
    }

    /// Модель с вложенными моделями и глиной помнит, из чего собрана.
    #[test]
    fn forge_billet_lists_clay_and_scene_renders() {
        let p = project();
        let billet = p.join("scenes/3d/models/кузница/заготовка.rshape");
        let (_, deps) = render(&billet).unwrap();
        assert!(
            deps.iter().any(|d| d.to_string_lossy().ends_with(".clay")),
            "{deps:?}"
        );
        let (pic, deps) = render(&p.join("scenes/3d/forge.rspace")).unwrap();
        assert!(pic.rgba.chunks(4).any(|c| c[3] > 0));
        assert!(!deps.is_empty());
    }

    /// Готовые картинки читаются первыми, снимки — с последнего попрошенного.
    #[test]
    fn reads_go_first_and_newest_render_next() {
        let q = Queue::default();
        let p = |s: &str| PathBuf::from(s);
        q.push(Job::Render(p("сцена-1"), p("1.png")));
        q.push(Job::Render(p("сцена-60"), p("60.png")));
        q.push(Job::Read(p("старая"), p("с.png")));
        q.push(Job::Render(p("ящик.glb"), p("я.png")));
        let order: Vec<String> = (0..4)
            .map(|_| match q.pop() {
                Some(Job::Read(f, _)) | Some(Job::Render(f, _)) => f.display().to_string(),
                None => String::new(),
            })
            .collect();
        assert_eq!(order, ["старая", "ящик.glb", "сцена-60", "сцена-1"]);
        q.close();
        assert!(q.pop().is_none());
    }

    /// Уменьшенная копия вдвое меньше, прозрачные точки не темнят край.
    #[test]
    fn half_keeps_colour_at_edges() {
        let mut rgba = vec![0u8; 4 * 4 * 4];
        // Левый верхний квадрат 2×2: одна точка красная непрозрачная, остальные пустые.
        rgba[..4].copy_from_slice(&[200, 0, 0, 255]);
        let small = half(&Picture { size: 4, rgba });
        assert_eq!(small.size, 2);
        assert_eq!(&small.rgba[..4], &[200, 0, 0, 64]);
        assert_eq!(small.rgba[4 * 3 + 3], 0);
    }

    /// Листание папки с тысячами рисунков не копит миниатюры сверх предела: давно не
    /// показанные выбрасываются, видимые остаются (раньше редактор падал на 3840 текстурах).
    #[test]
    fn thumbnails_stay_under_the_limit() {
        let ctx = egui::Context::default();
        let mut thumbs = Thumbs::new(None);
        let tex = |i: usize| {
            let img = egui::ColorImage::filled([2, 2], egui::Color32::WHITE);
            ctx.load_texture(format!("t{i}"), img, egui::TextureOptions::LINEAR)
        };
        for i in 0..3000 {
            if i % 100 == 0 {
                thumbs.poll(&ctx);
                assert!(
                    thumbs.kept() <= MAX_KEPT + 100,
                    "миниатюр {}",
                    thumbs.kept()
                );
            }
            let file = PathBuf::from(format!("ph/{i}.svg"));
            thumbs.textures.insert(file, (tex(i), tex(i), thumbs.tick));
        }
        thumbs.poll(&ctx);
        // Последние показанные на месте.
        assert!(thumbs.textures.contains_key(Path::new("ph/2999.svg")));
        assert!(!thumbs.textures.contains_key(Path::new("ph/0.svg")));
    }

    /// Старая миниатюра другого размера считается несвежей и снимается заново.
    #[test]
    fn old_size_thumbnail_is_stale() {
        let dir = std::env::temp_dir().join(format!("reyvec-thumb-size-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("a.shape.ron");
        std::fs::write(&file, "x").unwrap();
        let thumb = dir.join("a.png");
        let old = Picture {
            size: 128,
            rgba: vec![0; 128 * 128 * 4],
        };
        save(&thumb, &old, &[]).unwrap();
        assert!(!fresh(&file, &thumb));
        let new = Picture {
            size: SIZE,
            rgba: vec![0; (SIZE * SIZE * 4) as usize],
        };
        save(&thumb, &new, &[]).unwrap();
        assert!(fresh(&file, &thumb));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Миниатюры для просмотра глазами: `target/editor-preview/thumb-*.png`.
    #[test]
    #[ignore = "пишет картинки для просмотра глазами"]
    fn thumbs_preview() {
        let p = project();
        let out = p.join("target/editor-preview");
        for (name, file) in [
            ("стеллаж", "scenes/3d/models/склад/стеллаж.rshape"),
            ("конвейер", "scenes/3d/models/завод/конвейер.rshape"),
            ("заготовка", "scenes/3d/models/кузница/заготовка.rshape"),
            ("наковальня", "scenes/3d/models/кузница/наковальня.rshape"),
            ("кузница", "scenes/3d/forge.rspace"),
            ("комната", "scenes/first-room.rscene"),
            ("холмы", "scenes/earth-hills.rscene"),
            ("головоломка", "scenes/puzzle-room.rscene"),
            ("логика", "scenes/logic-room.rscene"),
            ("экран-демо", "ui/demo.rui"),
            ("экран-hud", "ui/hud.rui"),
            ("экран-пауза", "ui/pause.rui"),
            ("экран-телефон", "ui/phone.rui"),
        ] {
            let started = std::time::Instant::now();
            let (pic, deps) = render(&p.join(file)).unwrap();
            println!("{name}: {:?}", started.elapsed());
            save(&out.join(format!("thumb-{name}.png")), &pic, &deps).unwrap();
            if let Some(Ok(f)) = big(&p.join(file), 2560) {
                image::RgbaImage::from_raw(f.w as u32, f.h as u32, f.rgba)
                    .unwrap()
                    .save(out.join(format!("big-{name}.png")))
                    .unwrap();
            }
        }
    }

    /// А.11: у каждой сцены 2D примера есть миниатюра-схема: фигуры видны, кадр не пустой.
    #[test]
    fn every_2d_scene_gets_a_picture() {
        let p = project();
        let mut seen = 0;
        for e in std::fs::read_dir(p.join("scenes")).unwrap().flatten() {
            let f = e.path();
            if f.extension().is_none_or(|x| x != "rscene")
                || !std::fs::read_to_string(&f).is_ok_and(|t| t.contains("\"reyvec-scene\""))
            {
                continue;
            }
            seen += 1;
            let (pic, _) = render(&f).unwrap_or_else(|e| panic!("{}: {e}", f.display()));
            let back = [pic.rgba[0], pic.rgba[1], pic.rgba[2]];
            let other = pic.rgba.chunks_exact(4).filter(|c| c[..3] != back).count();
            assert!(other > 2000, "{}: фигур не видно ({other})", f.display());
        }
        assert!(seen >= 4, "сцен 2D: {seen}");
    }

    /// Уровни 3D игры-примера снимаются: `Some(…)` у камеры и героя в файле не обязателен,
    /// как и в движке (прежде миниатюра сцены без `Some` не снималась вовсе).
    #[test]
    fn every_3d_level_of_the_demo_gets_a_picture() {
        fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
            for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
                let f = e.path();
                if f.is_dir() {
                    walk(&f, out);
                } else if std::fs::read_to_string(&f).is_ok_and(|t| t.contains("\"reyvec-space\""))
                {
                    out.push(f);
                }
            }
        }
        let mut levels = Vec::new();
        walk(&project().join("games/demo/scenes"), &mut levels);
        assert!(levels.len() >= 2, "уровней 3D: {levels:?}");
        for f in &levels {
            let (pic, _) = render(f).unwrap_or_else(|e| panic!("{}: {e}", f.display()));
            let seen = pic.rgba.chunks_exact(4).filter(|c| c[3] > 0).count();
            assert!(seen > 1000, "{}: пустой кадр ({seen})", f.display());
        }
    }

    /// А.11: экраны `.rui` примера снимаются разложенными: блоки и буквы видны.
    #[test]
    fn every_screen_gets_a_picture() {
        let p = project();
        let mut seen = 0;
        for e in std::fs::read_dir(p.join("ui")).unwrap().flatten() {
            let f = e.path();
            if f.extension().is_none_or(|x| x != "rui") {
                continue;
            }
            let (pic, _) = render(&f).unwrap_or_else(|e| panic!("{}: {e}", f.display()));
            let mid = (SIZE as usize / 2 * SIZE as usize) * 4;
            let back = [pic.rgba[mid], pic.rgba[mid + 1], pic.rgba[mid + 2]];
            let other = pic
                .rgba
                .chunks_exact(4)
                .filter(|c| c[3] > 0 && c[..3] != back)
                .count();
            // Экран без данных игры бывает пуст (значки над станками): снимок есть, фон.
            if other > 300 {
                seen += 1;
            }
        }
        assert!(seen >= 3, "непустых экранов: {seen}");
    }

    #[test]
    fn saved_thumbnail_is_fresh_until_file_changes() {
        let root = std::env::temp_dir().join(format!("reyvec-thumbs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let model = root.join("assets/куб.shape.ron");
        std::fs::create_dir_all(model.parent().unwrap()).unwrap();
        std::fs::write(
            &model,
            "(format: \"reyvec-shape\", version: 1, shape: Box(size: (1.0, 1.0, 1.0)))",
        )
        .unwrap();
        let thumb = thumb_path(&root, &model).unwrap();
        assert!(thumb.starts_with(root.join(DIR)));
        assert!(!fresh(&model, &thumb));
        let (pic, deps) = render(&model).unwrap();
        save(&thumb, &pic, &deps).unwrap();
        assert!(fresh(&model, &thumb));
        let back = read_png(&thumb).unwrap();
        assert_eq!((back.size, back.rgba.len()), (SIZE, pic.rgba.len()));
        // Сохранили модель позже снимка — миниатюра устарела.
        std::thread::sleep(std::time::Duration::from_millis(20));
        let later = SystemTime::now() + std::time::Duration::from_secs(5);
        let f = std::fs::File::options().write(true).open(&model).unwrap();
        f.set_modified(later).unwrap();
        assert!(!fresh(&model, &thumb));
        let _ = std::fs::remove_dir_all(&root);
    }
}
