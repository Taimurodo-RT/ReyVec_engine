//! Эффекты прямо в мире (Эф.3): огонь, портал, щит из библиотеки шейдерных эффектов
//! (`engine-content/fx/*.slang`, Эф.1) без экрана интерфейса.
//!
//! В файле сцены — список `effects`: какой файл эффекта, где стоит, какого размера (м),
//! куда смотрит и его настройки по именам из шапки файла. Эффект — прямоугольник в
//! мире: видеокарта рисует его поверх освещённого кадра 3D, прозрачно, а там, где
//! стена ближе, — не рисует (с мягким краем там, где эффект входит в пол).
//!
//! Здесь — чтение записи и где прямоугольник стоит в кадре ([`SceneEffect::quad`]);
//! шапку и шейдер разбирает видеокарта (`reyvec-gpu/src/world_fx.rs`).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use glam::{Mat3, Vec3};
use serde::Deserialize;

/// Эффект в файле сцены.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EffectEntry {
    #[serde(default)]
    pub name: String,
    /// Файл эффекта: `engine:/fx/ogon.slang` — с полки движка, иначе от папки сцены.
    pub fx: String,
    /// Едет за предметом сцены с этим именем (`on: "факел"`): тогда `at` и `turn` —
    /// от предмета, в его поворотах, и эффект прячется вместе с ним. Пусто — стоит сам.
    #[serde(default)]
    pub on: String,
    /// Середина прямоугольника, м.
    #[serde(default)]
    pub at: [f32; 3],
    /// Ширина и высота, м.
    #[serde(default = "one_by_one")]
    pub size: [f32; 2],
    /// Куда смотрит лицо.
    #[serde(default)]
    pub face: EffectFace,
    /// Поворот, градусы (как у моделей), для `face: Fixed`: без поворота лицо смотрит
    /// на +Z.
    #[serde(default)]
    pub turn: [f32; 3],
    /// Настройки эффекта по именам из шапки файла: `{"height": 1.2, "tint": "#FF8000"}`.
    /// Вариант выбора — словом: `{"shape": "Круг"}`. Чего нет — значение по умолчанию.
    #[serde(default)]
    pub args: BTreeMap<String, EffectArg>,
    /// Во сколько раз ярче: больше 1 — вокруг ореол свечения кадра.
    #[serde(default = "one")]
    pub glow: f32,
    /// Мягкий край там, где эффект входит в стену или пол, м (0 — резкий).
    #[serde(default = "soft")]
    pub soft: f32,
    /// Края прямоугольника гаснут на эту долю ширины и высоты (0 — не гаснут, 0,3 —
    /// почти круг): огонь и лужа без прямых краёв.
    #[serde(default)]
    pub fade: f32,
}

fn one_by_one() -> [f32; 2] {
    [1.0, 1.0]
}

fn one() -> f32 {
    1.0
}

fn soft() -> f32 {
    0.2
}

/// Куда смотрит лицо эффекта.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum EffectFace {
    /// Стоит прямо и поворачивается к камере только вокруг вертикали: огонь, дым.
    #[default]
    Upright,
    /// Всегда лицом к камере: искры, сияние вокруг лампы.
    Camera,
    /// Как поставлен (`turn`): портал в стене, вода на полу.
    Fixed,
}

/// Значение настройки: число или текст (вариант выбора, цвет «#RRGGBB»). Общее с
/// эффектами сцен 2D.
pub use reyvec_frame::EffectArg;

/// Эффект сцены, готовый к кадрам: запись и текст файла эффекта.
#[derive(Clone, Debug, PartialEq)]
pub struct SceneEffect {
    pub entry: EffectEntry,
    /// Путь, как в файле сцены: для сообщений.
    pub path: String,
    /// Полный путь к файлу (за ним следят, как за моделями).
    pub file: PathBuf,
    /// Текст файла эффекта.
    pub source: Arc<str>,
    /// Шапка файла разобрана, настройки записи легли поверх (Ар.5б).
    pub look: reyvec_frame::EffectLook,
    /// Номер предмета, за которым едет эффект (`on`).
    pub object: Option<usize>,
}

/// Где прямоугольник эффекта в этом кадре: середина и половины сторон (вправо и вверх
/// по картинке эффекта).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EffectQuad {
    pub center: Vec3,
    pub right: Vec3,
    pub up: Vec3,
}

impl SceneEffect {
    /// Читает файл эффекта записи. `label` — для ошибки.
    pub fn load(entry: &EffectEntry, dir: Option<&Path>, label: &str) -> Result<Self, String> {
        if entry.fx.trim().is_empty() {
            return Err(format!(
                "{label}: какой эффект — fx: \"engine:/fx/ogon.slang\""
            ));
        }
        if !(entry.size[0] > 0.0 && entry.size[1] > 0.0) {
            return Err(format!("{label}: size — ширина и высота больше нуля"));
        }
        let file = reyvec_files::path_of(dir, &entry.fx);
        let source = std::fs::read_to_string(&file)
            .map_err(|e| format!("{label}: файл эффекта {}: {e}", file.display()))?;
        if !source.contains("effect(") {
            return Err(format!(
                "{label}: в {} нет функции effect(uv, size, time)",
                entry.fx
            ));
        }
        Ok(Self {
            look: reyvec_fx::look(&source, &entry.args),
            entry: entry.clone(),
            path: entry.fx.clone(),
            file,
            source: source.into(),
            object: None,
        })
    }

    /// Прямоугольник в кадре при глазе `eye`, сам по себе.
    pub fn quad(&self, eye: Vec3) -> EffectQuad {
        self.quad_on(eye, None)
    }

    /// Прямоугольник в кадре при глазе `eye`; `on` — где сейчас предмет, за которым едет
    /// эффект, и его поворот.
    pub fn quad_on(&self, eye: Vec3, on: Option<(Vec3, Mat3)>) -> EffectQuad {
        let e = &self.entry;
        let (center, base) = match on {
            Some((at, turn)) => (at + turn * Vec3::from(e.at), turn),
            None => (Vec3::from(e.at), Mat3::IDENTITY),
        };
        let [w, h] = [e.size[0] * 0.5, e.size[1] * 0.5];
        let to_eye = eye - center;
        let (right, up) = match e.face {
            EffectFace::Fixed => {
                let m = base * reyvec_sdf::shape3d::rotation(e.turn);
                (m * Vec3::X, m * Vec3::Y)
            }
            EffectFace::Upright => {
                let flat = Vec3::new(to_eye.x, 0.0, to_eye.z);
                let look = flat.try_normalize().unwrap_or(Vec3::Z);
                (Vec3::Y.cross(look), Vec3::Y)
            }
            EffectFace::Camera => {
                let look = to_eye.try_normalize().unwrap_or(Vec3::Z);
                // Камера прямо сверху или снизу: верх картинки — вдоль −Z.
                let side = Vec3::Y.cross(look);
                let right = side.try_normalize().unwrap_or(Vec3::X);
                (right, look.cross(right))
            }
        };
        EffectQuad {
            center,
            right: right * w,
            up: up * h,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn effect(face: EffectFace, turn: [f32; 3]) -> SceneEffect {
        SceneEffect {
            entry: EffectEntry {
                name: String::new(),
                on: String::new(),
                fx: "fx.slang".into(),
                at: [1.0, 2.0, 3.0],
                size: [2.0, 4.0],
                face,
                turn,
                args: BTreeMap::new(),
                glow: 1.0,
                soft: 0.2,
                fade: 0.0,
            },
            path: "fx.slang".into(),
            file: PathBuf::new(),
            source: "".into(),
            look: Default::default(),
            object: None,
        }
    }

    fn close(a: Vec3, b: Vec3) -> bool {
        (a - b).length() < 1e-5
    }

    /// Огонь стоит прямо и смотрит на камеру только поворотом вокруг вертикали.
    #[test]
    fn upright_effect_turns_to_the_eye_around_vertical() {
        let q = effect(EffectFace::Upright, [0.0; 3]).quad(Vec3::new(1.0, 50.0, 13.0));
        assert!(close(q.up, Vec3::new(0.0, 2.0, 0.0)), "{q:?}");
        assert!(close(q.right, Vec3::new(1.0, 0.0, 0.0)), "{q:?}");
        // Лицо (правая × верх) — к глазу по горизонтали.
        let face = q.right.cross(q.up).normalize();
        assert!(close(face, Vec3::Z), "{face}");
        let q = effect(EffectFace::Upright, [0.0; 3]).quad(Vec3::new(11.0, 2.0, 3.0));
        assert!(close(q.right.cross(q.up).normalize(), Vec3::X));
    }

    /// Лицом к камере — и сверху тоже; глаз ровно сверху не ломает стороны.
    #[test]
    fn camera_effect_faces_the_eye() {
        let eye = Vec3::new(4.0, 6.0, 3.0);
        let q = effect(EffectFace::Camera, [0.0; 3]).quad(eye);
        let face = q.right.cross(q.up).normalize();
        assert!(
            close(face, (eye - Vec3::new(1.0, 2.0, 3.0)).normalize()),
            "{face}"
        );
        assert!((q.right.length() - 1.0).abs() < 1e-5 && (q.up.length() - 2.0).abs() < 1e-5);
        let q = effect(EffectFace::Camera, [0.0; 3]).quad(Vec3::new(1.0, 9.0, 3.0));
        assert!(q.right.is_finite() && q.up.is_finite() && q.right.length() > 0.5);
    }

    /// Поставленный (портал в стене) поворачивается, как модель.
    #[test]
    fn fixed_effect_uses_turn() {
        let q = effect(EffectFace::Fixed, [0.0, 90.0, 0.0]).quad(Vec3::ZERO);
        assert!(close(q.right.cross(q.up).normalize(), Vec3::X), "{q:?}");
        assert!(close(q.up, Vec3::new(0.0, 2.0, 0.0)));
    }

    /// За предметом: середина — от предмета в его повороте, лицо поставленного — тоже.
    #[test]
    fn effect_on_object_follows_its_place_and_turn() {
        let turn = reyvec_sdf::shape3d::rotation([0.0, 90.0, 0.0]);
        let on = Some((Vec3::new(10.0, 0.0, 0.0), turn));
        let q = effect(EffectFace::Fixed, [0.0; 3]).quad_on(Vec3::ZERO, on);
        // (1, 2, 3) повёрнуто на 90° вокруг Y: (3, 2, −1).
        assert!(close(q.center, Vec3::new(13.0, 2.0, -1.0)), "{q:?}");
        assert!(close(q.right.cross(q.up).normalize(), Vec3::X), "{q:?}");
        let q = effect(EffectFace::Upright, [0.0; 3]).quad_on(Vec3::new(13.0, 2.0, 9.0), on);
        assert!(
            close(q.up, Vec3::new(0.0, 2.0, 0.0))
                && close(q.right.cross(q.up).normalize(), Vec3::Z)
        );
    }

    /// Настройки в файле — числа и слова, целые числа тоже.
    #[test]
    fn entry_reads_args() {
        let e: EffectEntry = ron::from_str(
            r##"(fx: "engine:/fx/portal.slang", at: (0, 1, 0), size: (2, 2), face: Fixed,
                args: {"spin": 2, "radius": 0.3, "tint": "#FF8000"})"##,
        )
        .unwrap();
        assert_eq!(e.args["spin"], EffectArg::Number(2.0));
        assert_eq!(e.args["tint"], EffectArg::Text("#FF8000".into()));
        assert_eq!(e.face, EffectFace::Fixed);
        assert_eq!(e.glow, 1.0);
    }
}
