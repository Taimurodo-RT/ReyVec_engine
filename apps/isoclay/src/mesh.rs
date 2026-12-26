//! Треугольная модель на подставке (С.9а): файл glTF (`.glb`, `.gltf`) только смотрят —
//! размер, треугольники, материалы, анимации, сетка линиями. Рисует её тот же движок, что
//! в игре, поэтому вид совпадает; в файл IsoClay ничего не пишет.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use glam::Vec3;
use reyvec_files::import::{ImportSettings, MESH_EXTS, MeshSettings, Up, settings_of};
use reyvec_sdf::mesh3d::MAX_TRIANGLES;
use reyvec_sdf::model3d::{Model, load_turned, pose_part};

use crate::import::{Origin, open_file};
use crate::stand::Placement;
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
    pub path: PathBuf,
    /// Модель переведена из другого формата; тогда `path` — временный `.glb`.
    pub origin: Option<Origin>,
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

impl MeshView {
    pub fn open(path: &Path) -> Result<Self, String> {
        let stamp = stamp_of(path);
        // Записка импорта рядом с файлом (размер, какая ось вверх) — как в сцене.
        let note = match settings_of(path)? {
            Some(ImportSettings::Mesh(s)) => s,
            _ => MeshSettings::default(),
        };
        let load = |scale: f32| load_turned(path, note.scale * scale, note.up == Up::Z);
        let mut model = load(1.0)?;
        let count = model.triangle_count();
        if count > MAX_TRIANGLES {
            return Err(format!(
                "«{}»: {count} треугольников, движок рисует модели до {MAX_TRIANGLES}. \
                 Упростите модель (в Blender — Decimate)",
                path.display()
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
            origin: None,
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
            changed: true,
            stamp,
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
        Ok(m)
    }

    /// Файл, который открыл человек; у модели из пака его нет.
    pub fn source(&self) -> Option<&Path> {
        match &self.origin {
            Some(o) => o.source.as_deref(),
            None => Some(&self.path),
        }
    }

    /// Имя для человека.
    pub fn title(&self) -> String {
        self.origin
            .as_ref()
            .map_or_else(|| self.name(), |o| o.title.clone())
    }

    /// Имя файла, который рисует движок.
    pub fn name(&self) -> String {
        self.path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default()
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
            let playing = self.clip.map(|c| &self.clips[c].0);
            new.clip = playing.and_then(|name| new.clips.iter().position(|c| c.0 == *name));
            new.paused = self.paused;
            new.wire = self.wire;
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
