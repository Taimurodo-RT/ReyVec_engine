//! Треугольная модель на подставке (С.9а): файл glTF (`.glb`, `.gltf`) — размер,
//! треугольники, материалы, анимации, сетка линиями. Рисует её тот же движок, что в игре,
//! поэтому вид совпадает. Правки — в `tools`, запись на место — здесь.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use glam::Vec3;
use reyvec_files::import::{ImportSettings, MESH_EXTS, MeshSettings, Up, settings_of};
use reyvec_mesh_import::folder::backup_of;
use reyvec_sdf::mesh3d::triangle_limit;
use reyvec_sdf::model3d::{Model, load_turned, pose_part};

use crate::import::{Origin, Temp, open_file};
use crate::stand::Placement;
use crate::tools::{self, Base, Edit, Tools};
use crate::wire::{self, Edge, Wire};

/// Радиус модели на подставке, при котором её показывают как есть. Крошечные и огромные
/// (часто файл записан в сантиметрах) на подставке приводятся к этим пределам, иначе
/// камера, лампы и дымка сцены для них не годятся. Размер в панели — настоящий.
const SHOWN_RADIUS: (f32, f32) = (0.15, 12.0);
/// Как часто смотреть, не сохранили ли файл заново.
const WATCH_EVERY: Duration = Duration::from_millis(500);

/// Материал модели для списка.
#[derive(Clone, Debug, PartialEq)]
pub struct MaterialInfo {
    pub name: String,
    /// Цвет из файла, линейный.
    pub color: [f32; 3],
    /// Размер текстуры цвета, если она есть.
    pub texture: Option<[u32; 2]>,
    pub triangles: usize,
}

pub struct MeshView {
    /// Файл, который рисует движок: сама модель или временный `.glb` с правками.
    pub path: PathBuf,
    /// Временная папка, если `path` в ней.
    pub temp: Option<Temp>,
    /// Открытый `.glb` или `.gltf`: «Сохранить» пишет в него.
    pub file: Option<PathBuf>,
    /// Модель переведена из другого формата; тогда `file` нет.
    pub origin: Option<Origin>,
    /// Правка модели; ошибка — почему этот файл не правится.
    pub tools: Result<Box<Tools>, String>,
    /// Куда сохранили в проект.
    pub saved: Option<PathBuf>,
    /// Модель в размере подставки.
    model: Model,
    /// Во сколько раз модель на подставке больше настоящей (обычно 1).
    pub view_scale: f32,
    /// Настоящий размер: ширина, высота, глубина в метрах.
    pub size: Vec3,
    pub at: Placement,
    pub materials: Vec<MaterialInfo>,
    /// Имена и длины (с) анимаций.
    pub clips: Vec<(String, f32)>,
    /// Какая анимация играет; `None` — поза покоя.
    pub clip: Option<usize>,
    pub paused: bool,
    /// Время анимации, секунды.
    pub clock: f32,
    /// Показать сетку линиями.
    pub wire: bool,
    edges: Vec<Edge>,
    wire_cache: Option<Wire>,
    /// Рёбра форм столкновений из файла (С.9п), в размере подставки.
    pub hull_edges: Vec<[Vec3; 2]>,
    /// Треугольников в каждой дальней версии (С.9п).
    pub lod_triangles: Vec<usize>,
    /// Подставке нужна новая сцена.
    pub changed: bool,
    stamp: Option<SystemTime>,
    looked: Instant,
}

pub fn is_mesh(path: &Path) -> bool {
    path.extension().is_some_and(|e| {
        let e = e.to_string_lossy().to_lowercase();
        MESH_EXTS.contains(&e.as_str())
    })
}

fn stamp_of(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

fn bounds(model: &Model) -> (Vec3, Vec3) {
    model
        .parts
        .iter()
        .flat_map(|p| p.triangles.iter().flatten())
        .fold((Vec3::INFINITY, Vec3::NEG_INFINITY), |(lo, hi), p| {
            (lo.min(*p), hi.max(*p))
        })
}

/// Во сколько раз увеличить модель радиусом `radius`, чтобы она годилась подставке.
fn view_scale(radius: f32) -> f32 {
    radius.clamp(SHOWN_RADIUS.0, SHOWN_RADIUS.1) / radius
}

fn load(path: &Path, note: MeshSettings, scale: f32) -> Result<Model, String> {
    load_turned(path, note.scale * scale, note.up == Up::Z)
}

impl MeshView {
    pub fn open(path: &Path) -> Result<Self, String> {
        Self::open_base(path, path)
    }

    /// Открыть `file`, взяв его содержимое из `from` (исходный вид модели).
    fn open_base(file: &Path, from: &Path) -> Result<Self, String> {
        let stamp = stamp_of(file);
        // Записка импорта рядом с файлом (размер, какая ось вверх) — как в сцене.
        let note = match settings_of(file)? {
            Some(ImportSettings::Mesh(s)) => s,
            _ => MeshSettings::default(),
        };
        let model = load(from, note, 1.0)?;
        let count = model.triangle_count();
        // Модель без скелета лежит на видеокарте (С.9е): ей предел больше.
        let limit = triangle_limit(model.skeleton.is_some());
        let points: Vec<Vec3> = model
            .parts
            .iter()
            .flat_map(|p| p.triangles.iter().flatten().copied())
            .collect();
        drop(model);
        let gltf = file
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("gltf"));
        let base = if gltf {
            Err("у .gltf данные лежат в нескольких файлах: правятся только .glb".to_string())
        } else {
            std::fs::read(from)
                .map_err(|e| e.to_string())
                .and_then(|b| Base::new(b, note, points))
                .map(|mut b| {
                    b.limit = limit;
                    b
                })
        };
        let same = from == file;
        let mut edit = Edit::default();
        let mut m = match &base {
            // Слишком подробную движок не нарисует: показываем упрощённую.
            Ok(base) if count > limit => {
                let mut tries = 0;
                edit.keep = limit as f32 / count as f32 * 0.98;
                loop {
                    match tools::look(base, &edit) {
                        Err(_) if tries < 6 => {
                            tries += 1;
                            edit.keep *= 0.75;
                        }
                        r => break r.map_err(|e| format!("«{}»: {e}", file.display()))?,
                    }
                }
            }
            Ok(base) if !same => tools::look(base, &edit)?,
            _ => Self::look(from, note)?,
        };
        m.file = Some(file.to_path_buf());
        m.stamp = stamp;
        m.tools = base.map(|b| Box::new(Tools::new(b, edit, same.then(Edit::default))));
        if let (Ok(t), false) = (&mut m.tools, same) {
            t.reverted = true;
        }
        Ok(m)
    }

    /// Файл `path` на подставке, без правки.
    pub fn look(path: &Path, note: MeshSettings) -> Result<Self, String> {
        let load = |scale: f32| load(path, note, scale);
        let mut model = load(1.0)?;
        let count = model.triangle_count();
        let limit = triangle_limit(model.skeleton.is_some());
        if count > limit {
            return Err(format!(
                "«{}»: {count} треугольников, движок рисует {} до {limit}",
                path.display(),
                if model.skeleton.is_some() {
                    "модели со скелетом"
                } else {
                    "модели"
                }
            ));
        }
        let (lo, hi) = bounds(&model);
        let size = hi - lo;
        let radius = size.length() * 0.5;
        if !(radius.is_finite() && radius > 0.0) {
            return Err(format!("«{}»: у модели нет размера", path.display()));
        }
        let view_scale = view_scale(radius);
        if view_scale != 1.0 {
            model = load(view_scale)?;
        }
        let (lo, hi) = bounds(&model);
        let materials = model
            .parts
            .iter()
            .map(|p| MaterialInfo {
                name: p.material.clone(),
                color: p.color,
                texture: p
                    .texture
                    .and_then(|t| model.textures.get(t))
                    .map(|t| [t.width, t.height]),
                triangles: p.triangles.len(),
            })
            .collect();
        let clips = model.skeleton.as_ref().map_or_else(Vec::new, |s| {
            s.clips.iter().map(|c| (c.name.clone(), c.length)).collect()
        });
        let rest: Vec<[Vec3; 3]> = model
            .parts
            .iter()
            .flat_map(|p| p.triangles.iter().copied())
            .collect();
        Ok(Self {
            path: path.to_path_buf(),
            temp: None,
            file: None,
            origin: None,
            tools: Err(String::new()),
            saved: None,
            view_scale,
            size,
            at: Placement::around(lo, hi),
            materials,
            clips,
            clip: None,
            paused: false,
            clock: 0.0,
            wire: false,
            edges: wire::edges(&rest),
            wire_cache: None,
            hull_edges: model
                .hulls
                .iter()
                .flat_map(|h| reyvec_mesh_import::edit::hull_edges(h))
                .collect(),
            lod_triangles: model
                .lods
                .iter()
                .map(|l| l.iter().map(|p| p.triangles.len()).sum())
                .collect(),
            changed: true,
            stamp: None,
            looked: Instant::now(),
            model,
        })
    }

    /// Модель, переведённая из другого формата: `glb` — временный файл.
    pub fn open_import(glb: &Path, origin: Origin) -> Result<Self, String> {
        // В ошибке имя исходника, а не временного файла.
        let temp = format!("«{}»", glb.display());
        let mut m =
            Self::open(glb).map_err(|e| e.replace(&temp, &format!("«{}»", origin.title)))?;
        m.stamp = origin.source.as_deref().and_then(stamp_of);
        m.origin = Some(origin);
        m.file = None;
        if let Ok(t) = &mut m.tools {
            t.written = None;
        }
        Ok(m)
    }

    /// Поставить на подставку ту же модель с другими правками.
    fn adopt(&mut self, new: Self) {
        let old = std::mem::replace(self, new);
        self.file = old.file;
        self.origin = old.origin;
        self.saved = old.saved;
        self.tools = old.tools;
        self.stamp = old.stamp;
        self.looked = old.looked;
        self.keep_look(&old.clips, old.clip, old.clock, old.paused, old.wire);
    }

    /// Анимация и сетка остаются включёнными.
    fn keep_look(
        &mut self,
        clips: &[(String, f32)],
        clip: Option<usize>,
        clock: f32,
        paused: bool,
        wire: bool,
    ) {
        let playing = clip.and_then(|c| clips.get(c)).map(|c| &c.0);
        self.clip = playing.and_then(|name| self.clips.iter().position(|c| c.0 == *name));
        self.clock = clock;
        self.paused = paused;
        self.wire = wire;
    }

    /// Правки доходят до подставки. `held` — кнопка мыши нажата: правка ещё идёт.
    pub fn poll_tools(&mut self, held: bool) -> Result<(), String> {
        let Ok(t) = &mut self.tools else {
            return Ok(());
        };
        if !held {
            t.settle();
        }
        if let Some(new) = t.poll() {
            self.adopt(new?);
        }
        Ok(())
    }

    /// Дождаться, чтобы на подставке (и в `path`) были все правки.
    pub fn finish(&mut self) -> Result<(), String> {
        if let Ok(t) = &mut self.tools {
            t.settle();
        }
        while let Ok(t) = &mut self.tools {
            match t.poll() {
                Some(new) => self.adopt(new?),
                None if t.busy() => std::thread::sleep(Duration::from_millis(2)),
                None => break,
            }
        }
        Ok(())
    }

    pub fn dirty(&self) -> bool {
        self.tools.as_ref().is_ok_and(|t| t.dirty())
    }

    pub fn mark_written(&mut self) {
        if let Ok(t) = &mut self.tools {
            t.written = Some(t.edit.clone());
            t.reverted = false;
        }
    }

    /// Записать модель на место. Перед первой записью рядом остаётся исходный вид
    /// (`.glb.bak`); вернулись к нему — он больше не нужен.
    pub fn write(&mut self) -> Result<PathBuf, String> {
        let Some(file) = self.file.clone() else {
            return Err("у модели нет своего файла .glb".into());
        };
        self.finish()?;
        let t = self.tools.as_ref().map_err(Clone::clone)?;
        let fail = |e: std::io::Error| format!("«{}» не записать: {e}", file.display());
        let glb = t.base.build(&t.edit)?;
        let backup = backup_of(&file);
        let first = !backup.exists();
        if first {
            // Через черновик: оборванная копия не должна сойти за исходный вид.
            let draft = file.with_extension("glb.bak.tmp");
            std::fs::copy(&file, &draft)
                .and_then(|_| std::fs::rename(&draft, &backup))
                .map_err(fail)?;
        }
        let draft = file.with_extension("glb.tmp");
        let done = std::fs::write(&draft, &glb).and_then(|()| std::fs::rename(&draft, &file));
        if let Err(e) = done {
            std::fs::remove_file(&draft).ok();
            return Err(fail(e));
        }
        if std::fs::read(&backup).is_ok_and(|b| b == glb) {
            std::fs::remove_file(&backup).ok();
        }
        self.stamp = stamp_of(&file);
        self.mark_written();
        Ok(file)
    }

    /// Есть ли исходный вид, к которому можно вернуться.
    pub fn has_backup(&self) -> bool {
        self.file.as_ref().is_some_and(|f| backup_of(f).is_file())
    }

    /// Показать исходный вид модели. Файл меняется, только когда его сохранят.
    pub fn revert(&mut self) -> Result<(), String> {
        let file = self.file.clone().ok_or("у модели нет своего файла")?;
        let mut new = Self::open_base(&file, &backup_of(&file))?;
        new.saved = self.saved.take();
        new.keep_look(&self.clips, self.clip, self.clock, self.paused, self.wire);
        *self = new;
        Ok(())
    }

    /// Файл, который открыл человек; у модели из пака его нет.
    pub fn source(&self) -> Option<&Path> {
        match &self.origin {
            Some(o) => o.source.as_deref(),
            None => self.file.as_deref(),
        }
    }

    /// Имя для человека.
    pub fn title(&self) -> String {
        match (&self.origin, &self.file) {
            (Some(o), _) => o.title.clone(),
            (None, Some(f)) => f
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
            (None, None) => self.name(),
        }
    }

    /// Имя файла, который рисует движок.
    pub fn name(&self) -> String {
        self.path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default()
    }

    /// Где луч (оси подставки, как у камеры) впервые задевает модель.
    pub fn pick(&self, origin: Vec3, dir: Vec3) -> Option<Vec3> {
        let mut best = f32::INFINITY;
        for t in self.posed() {
            // Мёллер — Трумбор.
            let (e1, e2) = (t[1] - t[0], t[2] - t[0]);
            let p = dir.cross(e2);
            let det = e1.dot(p);
            if det.abs() < 1e-12 {
                continue;
            }
            let inv = 1.0 / det;
            let s = origin - t[0];
            let u = s.dot(p) * inv;
            if !(0.0..=1.0).contains(&u) {
                continue;
            }
            let q = s.cross(e1);
            let v = dir.dot(q) * inv;
            if v < 0.0 || u + v > 1.0 {
                continue;
            }
            let d = e2.dot(q) * inv;
            if d > 0.0 && d < best {
                best = d;
            }
        }
        best.is_finite().then(|| origin + dir * best)
    }

    /// Границы модели на подставке в настоящем размере (без сдвига на подставку).
    pub fn real_bounds(&self) -> (Vec3, Vec3) {
        let (lo, hi) = bounds(&self.model);
        (lo / self.view_scale, hi / self.view_scale)
    }

    pub fn triangle_count(&self) -> usize {
        self.model.triangle_count()
    }

    pub fn play(&mut self, clip: Option<usize>) {
        if self.clip != clip {
            self.clip = clip;
            self.clock = 0.0;
            self.paused = false;
            self.changed = true;
        }
    }

    /// Прошло `dt` секунд.
    pub fn tick(&mut self, dt: f32) {
        if let Some((_, length)) = self.clip.and_then(|c| self.clips.get(c))
            && !self.paused
        {
            self.clock = if *length > 0.0 {
                (self.clock + dt).rem_euclid(*length)
            } else {
                0.0
            };
        }
    }

    /// Файл сохранили заново (например, из Blender): модель читается ещё раз, анимация и
    /// сетка остаются включёнными. `None` — файл прежний. Ошибка — на подставке остаётся
    /// прошлая модель до следующего сохранения.
    pub fn reload_if_saved(&mut self) -> Option<Result<(), String>> {
        if self.looked.elapsed() < WATCH_EVERY {
            return None;
        }
        self.looked = Instant::now();
        let source = self.source()?.to_path_buf();
        let stamp = stamp_of(&source);
        if stamp.is_none() || stamp == self.stamp {
            return None;
        }
        self.stamp = stamp;
        let new = match self.origin {
            Some(_) => open_file(&source),
            None => Self::open(&source),
        };
        Some(new.map(|mut new| {
            new.keep_look(&self.clips, self.clip, self.clock, self.paused, self.wire);
            new.saved = self.saved.take();
            // Несохранённые правки переходят на новый вид, если они к нему подходят: в
            // самом файле их ещё нет, и материалы те же.
            if let (Ok(old), Ok(t)) = (&self.tools, &mut new.tools) {
                let untouched = self.origin.is_some() || old.written == Some(Edit::default());
                let names = |t: &Tools| -> Vec<_> {
                    let all = t.base.materials.iter();
                    all.map(|m| (m.index, m.name.clone())).collect()
                };
                if old.dirty()
                    && untouched
                    && names(old) == names(t)
                    && old.base.pieces == t.base.pieces
                {
                    t.edit = old.edit.clone();
                }
            }
            *self = new;
        }))
    }

    /// Треугольники на подставке в позе этого момента.
    fn posed(&self) -> Vec<[Vec3; 3]> {
        let bones = match (&self.model.skeleton, self.clip) {
            (Some(s), Some(_)) => Some(s.matrices(self.clip, self.clock)),
            _ => None,
        };
        let shift = self.at.shift;
        self.model
            .parts
            .iter()
            .flat_map(|p| match &bones {
                Some(b) => pose_part(p, b).0,
                None => p.triangles.clone(),
            })
            .map(|t| t.map(|v| v + shift))
            .collect()
    }

    /// Линии сетки для окна просмотра `rect`; пока ни камера, ни поза не меняются —
    /// готовые.
    pub fn wire_mesh(
        &mut self,
        camera: &reyvec_sdf::Camera3D,
        rect: egui::Rect,
    ) -> Arc<egui::Mesh> {
        let key = (*camera, rect, self.clock, self.clip);
        if let Some(w) = &self.wire_cache
            && w.key == key
        {
            return w.mesh.clone();
        }
        let mesh = Arc::new(wire::build(&self.posed(), &self.edges, camera, rect));
        self.wire_cache = Some(Wire {
            key,
            mesh: mesh.clone(),
        });
        mesh
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn repo(file: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .join(file)
    }

    #[test]
    fn reads_colours_textures_and_clips() {
        let m = MeshView::open(&repo("scenes/3d/models/crate.glb")).unwrap();
        assert!(m.triangle_count() > 0 && m.view_scale == 1.0);
        assert!(m.materials.iter().any(|m| m.texture.is_some()));
        assert!(m.clips.is_empty());
        // Низ на подставке.
        let low = m.posed().iter().flatten().fold(f32::MAX, |y, p| y.min(p.y));
        assert!(low.abs() < 1e-4);

        let mut g = MeshView::open(&repo("games/demo/modeli/strazh.glb")).unwrap();
        assert!(!g.clips.is_empty());
        let rest = g.posed();
        g.play(Some(0));
        g.tick(g.clips[0].1 * 0.3);
        assert!(g.clock > 0.0);
        assert_ne!(rest, g.posed(), "анимация двигает модель");
        g.paused = true;
        let t = g.clock;
        g.tick(1.0);
        assert_eq!(g.clock, t);
    }

    #[test]
    fn tiny_and_huge_models_are_brought_to_the_stand() {
        assert_eq!(view_scale(1.0), 1.0);
        assert!((view_scale(100.0) * 100.0 - SHOWN_RADIUS.1).abs() < 1e-3);
        assert!((view_scale(0.001) * 0.001 - SHOWN_RADIUS.0).abs() < 1e-5);
    }

    #[test]
    fn saved_file_is_read_again_and_a_broken_one_keeps_the_model() {
        let dir = std::env::temp_dir().join(format!("isoclay-mesh-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("модель.GLB");
        assert!(is_mesh(&path) && !is_mesh(Path::new("a.rshape")));
        std::fs::copy(repo("scenes/3d/models/crate.glb"), &path).unwrap();
        let mut m = MeshView::open(&path).unwrap();
        let (n, old) = (m.triangle_count(), Instant::now() - WATCH_EVERY);
        m.wire = true;
        m.looked = old;
        assert!(m.reload_if_saved().is_none(), "файл прежний");
        let save = |bytes: &[u8], secs: u64| {
            std::fs::write(&path, bytes).unwrap();
            let f = std::fs::File::options().write(true).open(&path).unwrap();
            f.set_modified(SystemTime::now() + Duration::from_secs(secs))
                .unwrap();
        };
        save(b"oops", 10);
        m.looked = old;
        assert!(m.reload_if_saved().unwrap().is_err());
        assert_eq!(m.triangle_count(), n);
        save(
            &std::fs::read(repo("scenes/3d/models/machine.glb")).unwrap(),
            20,
        );
        m.looked = old;
        m.reload_if_saved().unwrap().unwrap();
        assert_ne!(m.triangle_count(), n);
        assert!(m.wire && m.changed);
        std::fs::remove_dir_all(&dir).ok();
    }
}
