//! Окна с интерьером (ФИ.2, `docs/roadmap/interery.md`).
//!
//! Комната за окном — обычная сцена «3D» (`.rspace`) с полем `room`: коробка комнаты и
//! проём окна на её передней стене. Стена с окном — плоскость z = 0, комната уходит в
//! −z (камера снаружи с поворотом 0 смотрит прямо в окно), x вправо, y вверх:
//!
//! ```ron
//! room: (size: (3, 3, 4), window: (min: (0.8, 0.9), size: (1.4, 1.6))),
//! ```
//!
//! Уровень ставит окна полем `interiors`: середина стекла, поворот вокруг вертикали,
//! файл комнаты и способ. Размер стекла — проём комнаты.
//!
//! ```ron
//! interiors: [(room: "rooms/kvartira.rspace", at: (3, 4.6, 0.004), turn: 0)],
//! ```
//!
//! Комнату снимают на процессоре ([`SdfRoom`] — лучом по полю расстояний её форм, свет —
//! лампы файла), снимки сжимает `reyvec-interior`. Это производная хранилища файлов
//! ([`RoomBakeDerive`]): ключ — содержимое комнаты, одна и та же комната в любом
//! уровне снимается один раз.

use std::sync::Arc;

use glam::{Vec2, Vec3};
use reyvec_interior::Pane;
use reyvec_interior::pack::{RoomBake, bake_room};
use reyvec_sdf::shape3d::{Lamp3, Material3, Program, compile_cpu};
use serde::Deserialize;

use crate::space_file::SpaceScene;

/// Проём окна на передней стене комнаты: левый нижний угол и размер, м.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WindowHole {
    pub min: [f32; 2],
    pub size: [f32; 2],
}

/// Поле `room` сцены-комнаты.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RoomEntry {
    /// Ширина, высота и глубина коробки комнаты, м.
    pub size: [f32; 3],
    pub window: WindowHole,
    /// Рассеянный свет в комнате (линейный цвет): чтобы углы без ламп не были чёрными.
    #[serde(default = "default_ambient")]
    pub ambient: [f32; 3],
}

fn default_ambient() -> [f32; 3] {
    [0.07, 0.07, 0.085]
}

impl RoomEntry {
    pub fn size(&self) -> Vec3 {
        Vec3::from(self.size)
    }

    pub fn pane(&self) -> Pane {
        Pane {
            min: Vec2::from(self.window.min),
            size: Vec2::from(self.window.size),
        }
    }

    /// Метры от стекла до точек съёмки 25 снимков: у витрины во всю стену — глубина
    /// комнаты (как на плакате «Shopfront parallax»), у окна меньше стены — 1,5 м (окно
    /// верно под углом до 54° вбок, см. тесты `reyvec-interior`).
    pub fn eye(&self) -> f32 {
        if self.window.size[0] >= 0.8 * self.size[0] {
            self.size[2]
        } else {
            1.5
        }
    }

    /// Точек в одном из 25 снимков: около 140 на метр окна (как у витрины пробы),
    /// кратно 8 (уровни уменьшения делят клетку ровно), не больше 480 (как на плакате).
    pub fn view(&self) -> [u32; 2] {
        let side = |m: f32| ((m * 140.0 / 8.0).round() as u32 * 8).clamp(32, 480);
        [side(self.window.size[0]), side(self.window.size[1])]
    }
}

/// Чем рисовать окно.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum InteriorMethod {
    /// Вблизи 25 снимками, вдали коробкой (плавно).
    #[default]
    Auto,
    /// Всегда 25 снимками.
    Views,
    /// Всегда коробкой (дёшево, для окон, к которым не приглядываются).
    Box,
}

/// Окно с интерьером в уровне.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InteriorEntry {
    /// Имя для редактора и скриптов.
    #[serde(default)]
    pub name: String,
    /// Файл сцены-комнаты (с полем `room`), путь от папки сцены.
    pub room: String,
    /// Середина стекла в мире.
    pub at: [f32; 3],
    /// Поворот вокруг вертикали, градусы: 0 — стекло смотрит на +z (комната в −z).
    #[serde(default)]
    pub turn: f32,
    #[serde(default)]
    pub method: InteriorMethod,
    /// Яркость комнаты: 1 — свет горит, около 0.1 — выключен.
    #[serde(default = "one")]
    pub light: f32,
    /// Комната отражена слева направо.
    #[serde(default)]
    pub mirror: bool,
    /// Штора сверху: доля высоты окна (0 — нет).
    #[serde(default)]
    pub blinds: f32,
}

fn one() -> f32 {
    1.0
}

impl InteriorMethod {
    pub fn to_draw(self) -> reyvec_interior::draw::Method {
        use reyvec_interior::draw::Method;
        match self {
            InteriorMethod::Auto => Method::Auto,
            InteriorMethod::Views => Method::Views,
            InteriorMethod::Box => Method::Box,
        }
    }
}

impl InteriorEntry {
    /// Единичные «вправо» и «вверх» по стеклу снаружи; вглубь — `up × right`.
    pub fn axes(&self) -> (Vec3, Vec3) {
        let a = self.turn.to_radians();
        (Vec3::new(a.cos(), 0.0, -a.sin()), Vec3::Y)
    }
}

/// Окно уровня с прочитанной комнатой.
#[derive(Clone)]
pub struct Interior {
    pub entry: InteriorEntry,
    /// Комната из файла; ошибка — словами для автора (окно тогда не рисуется).
    pub room: Result<Arc<SdfRoom>, String>,
}

impl std::fmt::Debug for Interior {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Interior")
            .field("entry", &self.entry)
            .field("room", &self.room.as_ref().map(|r| r.fingerprint()))
            .finish()
    }
}

impl PartialEq for Interior {
    fn eq(&self, other: &Self) -> bool {
        self.entry == other.entry
            && match (&self.room, &other.room) {
                (Ok(a), Ok(b)) => a.fingerprint() == b.fingerprint(),
                (Err(a), Err(b)) => a == b,
                _ => false,
            }
    }
}

thread_local! {
    /// Читается ли сейчас комната: окна внутри комнаты не читают своих комнат (иначе
    /// комната с окном на саму себя читалась бы без конца).
    static IN_ROOM: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Проверяет окна и читает их комнаты (пути — от папки сцены `dir`). Каждый файл
/// комнаты читается один раз и попадает в `files` (правка файла перечитывает сцену, как
/// правка модели).
pub(crate) fn load(
    list: Vec<InteriorEntry>,
    dir: Option<&std::path::Path>,
    files: &mut Vec<std::path::PathBuf>,
) -> Result<Vec<Interior>, String> {
    for (i, w) in list.iter().enumerate() {
        if w.room.trim().is_empty() {
            return Err(format!("interiors[{i}]: не указан файл комнаты (room)"));
        }
        if !(0.0..=1.0).contains(&w.blinds) {
            return Err(format!(
                "interiors[{i}]: штора blinds — доля высоты от 0 до 1, а не {}",
                w.blinds
            ));
        }
    }
    let nested = IN_ROOM.with(|c| c.get());
    let mut rooms: std::collections::HashMap<String, Result<Arc<SdfRoom>, String>> =
        std::collections::HashMap::new();
    let mut out = Vec::with_capacity(list.len());
    for entry in list {
        let room = rooms
            .entry(entry.room.clone())
            .or_insert_with(|| {
                if nested {
                    return Err("окна внутри комнаты не показываются".to_string());
                }
                let path = reyvec_files::path_of(dir, &entry.room);
                if !files.contains(&path) {
                    files.push(path.clone());
                }
                read_room(&path).map(Arc::new)
            })
            .clone();
        out.push(Interior { entry, room });
    }
    Ok(out)
}

/// Читает файл комнаты.
pub fn read_room(path: &std::path::Path) -> Result<SdfRoom, String> {
    let text =
        std::fs::read_to_string(path).map_err(|e| format!("комната {}: {e}", path.display()))?;
    IN_ROOM.with(|c| c.set(true));
    let scene = SpaceScene::parse_in(&text, path.parent());
    IN_ROOM.with(|c| c.set(false));
    let scene = scene.map_err(|e| format!("комната {}: {e}", path.display()))?;
    SdfRoom::from_scene(&scene).map_err(|e| format!("комната {}: {e}", path.display()))
}

/// Форма комнаты: программа, шар вокруг неё, светится ли.
type RoomShape = (Program, Option<(Vec3, f32)>, bool);

/// Комната из файла сцены для съёмки: формы (программы поля расстояний), материалы и
/// лампы кадра в начале сцены.
pub struct SdfRoom {
    entry: RoomEntry,
    /// Программа формы, шар вокруг неё и светится ли она (светящиеся тени не бросают).
    shapes: Vec<RoomShape>,
    materials: Vec<Material3>,
    lamps: Vec<Lamp3>,
    /// Сетка отсева: в каждой клетке — формы ближе [`MARGIN`] к ней.
    grid: Grid,
    /// Стабильный отпечаток содержимого (ключ производной).
    fingerprint: u64,
}

/// Клетка сетки отсева, м.
const CELL: f32 = 0.25;
/// Форма не в списке клетки — дальше этого от любой её точки: шаг луча не больше.
const MARGIN: f32 = 0.15;

/// Сетка отсева по коробке комнаты (в метрах сцены): без неё магазин с сотнями книг
/// снимался минуту.
#[derive(Default)]
struct Grid {
    min: Vec3,
    dims: [usize; 3],
    cells: Vec<Vec<u32>>,
}

impl Grid {
    fn build(size: Vec3, boxes: &[Option<(Vec3, Vec3)>]) -> Grid {
        let min = Vec3::new(0.0, 0.0, -size.z) - Vec3::splat(0.2);
        let span = size + Vec3::splat(0.4);
        let dims = [0, 1, 2].map(|i| ((span[i] / CELL).ceil() as usize).max(1));
        let mut cells = vec![Vec::new(); dims[0] * dims[1] * dims[2]];
        for z in 0..dims[2] {
            for y in 0..dims[1] {
                for x in 0..dims[0] {
                    let lo = min + Vec3::new(x as f32, y as f32, z as f32) * CELL;
                    let hi = lo + Vec3::splat(CELL);
                    let list = &mut cells[(z * dims[1] + y) * dims[0] + x];
                    for (k, b) in boxes.iter().enumerate() {
                        let near = b.is_none_or(|(bl, bh)| {
                            let gap = (bl - hi).max(lo - bh).max(Vec3::ZERO);
                            gap.length() <= MARGIN
                        });
                        if near {
                            list.push(k as u32);
                        }
                    }
                }
            }
        }
        Grid { min, dims, cells }
    }

    /// Формы у клетки точки `p`; `None` — точка вне сетки (считать все).
    fn at(&self, p: Vec3) -> Option<&[u32]> {
        let q = (p - self.min) / CELL;
        if q.min_element() < 0.0 {
            return None;
        }
        let [x, y, z] = [q.x as usize, q.y as usize, q.z as usize];
        if x >= self.dims[0] || y >= self.dims[1] || z >= self.dims[2] {
            return None;
        }
        Some(&self.cells[(z * self.dims[1] + y) * self.dims[0] + x])
    }
}

/// Точность попадания луча, м.
const HIT: f32 = 0.001;
/// Шагов луча не больше.
const STEPS: usize = 192;

impl SdfRoom {
    /// Комната из прочитанной сцены. Ошибка — у сцены нет поля `room` или форму нельзя
    /// посчитать на процессоре.
    pub fn from_scene(scene: &SpaceScene) -> Result<SdfRoom, String> {
        let entry = scene
            .room
            .ok_or("это не комната: в сцене нет поля room (коробка и окно)")?;
        let frame = scene.frame(0.0);
        let mut shapes = Vec::with_capacity(frame.shapes.len() + frame.glows.len());
        for (i, s) in frame.shapes.iter().chain(&frame.glows).enumerate() {
            let program = compile_cpu(s).map_err(|e| format!("форма {i}: {e:?}"))?;
            let bounds = program.bounds;
            shapes.push((program, bounds, false));
        }
        let mut room = SdfRoom {
            entry,
            shapes,
            materials: scene.materials.clone(),
            lamps: frame.lamps.clone(),
            grid: Grid::default(),
            fingerprint: 0,
        };
        let boxes: Vec<_> = room.shapes.iter().map(|s| s.0.bounds_box).collect();
        room.grid = Grid::build(entry.size(), &boxes);
        for k in 0..room.shapes.len() {
            let glow = room.material_of(k).is_some_and(|m| m.glow > 0.0);
            room.shapes[k].2 = glow;
        }
        room.fingerprint = reyvec_assets::stable_hash_of(&(
            "комната за окном",
            entry.size.map(f32::to_bits),
            entry.window.min.map(f32::to_bits),
            entry.window.size.map(f32::to_bits),
            entry.ambient.map(f32::to_bits),
            room.shapes.iter().map(|s| &s.0.words).collect::<Vec<_>>(),
            room.materials
                .iter()
                .map(|m| (m.color.map(f32::to_bits), m.glow.to_bits()))
                .collect::<Vec<_>>(),
            room.lamps
                .iter()
                .map(|l| {
                    (
                        l.at.map(f32::to_bits),
                        l.color.map(f32::to_bits),
                        l.power.to_bits(),
                        l.range.to_bits(),
                    )
                })
                .collect::<Vec<_>>(),
        ));
        Ok(room)
    }

    pub fn entry(&self) -> &RoomEntry {
        &self.entry
    }

    /// Стабильный отпечаток содержимого комнаты: тот же файл — тот же отпечаток.
    pub fn fingerprint(&self) -> u64 {
        self.fingerprint
    }

    /// Материал формы `k` по её середине (у формы из одной части — её материал).
    fn material_of(&self, k: usize) -> Option<&Material3> {
        let (program, bounds, _) = &self.shapes[k];
        let at = bounds.map_or(Vec3::ZERO, |b| b.0);
        let m = program.distance(at).1;
        self.materials.get(m as usize)
    }

    /// Поле всей комнаты в точке сцены: расстояние и материал. `shadow` — без
    /// светящихся форм.
    fn field(&self, p: Vec3, shadow: bool) -> (f32, u32) {
        let Some(list) = self.grid.at(p) else {
            return self.field_of(0..self.shapes.len() as u32, p, shadow, f32::INFINITY);
        };
        // Формы не из списка клетки дальше MARGIN: расстояние не больше него.
        self.field_of(list.iter().copied(), p, shadow, MARGIN)
    }

    fn field_of(
        &self,
        list: impl Iterator<Item = u32>,
        p: Vec3,
        shadow: bool,
        cap: f32,
    ) -> (f32, u32) {
        let mut best = (cap, u32::MAX);
        for k in list {
            let (program, bounds, glow) = &self.shapes[k as usize];
            if shadow && *glow {
                continue;
            }
            if let Some((c, r)) = bounds
                && p.distance(*c) - r > best.0
            {
                continue;
            }
            let d = program.distance(p);
            if d.0 < best.0 {
                best = d;
            }
        }
        best
    }

    /// Луч по сцене: расстояние до попадания (не дальше `far`).
    fn march(&self, from: Vec3, dir: Vec3, far: f32, shadow: bool) -> Option<(f32, u32)> {
        let mut t = 0.0;
        for _ in 0..STEPS {
            let (d, m) = self.field(from + dir * t, shadow);
            if d < HIT * (1.0 + t) && m != u32::MAX {
                return Some((t, m));
            }
            t += d.max(HIT);
            if t > far {
                return None;
            }
        }
        None
    }

    fn normal(&self, p: Vec3) -> Vec3 {
        let e = 0.001;
        let f = |q: Vec3| self.field(q, false).0;
        Vec3::new(
            f(p + Vec3::X * e) - f(p - Vec3::X * e),
            f(p + Vec3::Y * e) - f(p - Vec3::Y * e),
            f(p + Vec3::Z * e) - f(p - Vec3::Z * e),
        )
        .normalize_or(Vec3::Y)
    }
}

/// Из метров комнаты (z вглубь) в метры сцены (z к окну) и обратно.
fn to_scene(p: Vec3) -> Vec3 {
    Vec3::new(p.x, p.y, -p.z)
}

impl reyvec_interior::Scene for SdfRoom {
    fn size(&self) -> Vec3 {
        self.entry.size()
    }

    fn look(&self, from: Vec3, dir: Vec3) -> (Vec3, Option<f32>) {
        let size = self.entry.size();
        let o = to_scene(from);
        let d = to_scene(dir).normalize();
        let far = size.length() * 2.0 + 1.0;
        let Some((t, m)) = self.march(o, d, far, false) else {
            return (Vec3::ZERO, None);
        };
        let p = o + d * t;
        let n = self.normal(p);
        let mat = self.materials.get(m as usize);
        let albedo = mat.map_or(Vec3::splat(0.5), |m| Vec3::from(m.color));
        let glow = mat.map_or(0.0, |m| m.glow);
        // Свет как в кадре движка (`lamp_falloff` в shaders/include/space.slang): яркость
        // на 1 м, плавное угасание к границе, жёсткая тень.
        let ambient = Vec3::from(self.entry.ambient);
        let mut light = ambient * (0.75 + 0.25 * n.y);
        let start = p + n * 0.003;
        for lamp in &self.lamps {
            let to = Vec3::from(lamp.at) - start;
            let dist = to.length();
            let dir_l = to / dist.max(1e-4);
            let cos = n.dot(dir_l);
            if cos <= 0.0 || dist > lamp.range {
                continue;
            }
            if self.march(start, dir_l, dist - 0.05, true).is_some() {
                continue;
            }
            let x = (dist / lamp.range.max(1e-3)).min(1.0);
            let fade = (1.0 - x.powi(4)).max(0.0);
            light +=
                Vec3::from(lamp.color) * (lamp.power * fade * fade / (dist * dist + 1.0) * cos);
        }
        let c = albedo * glow + albedo * light;
        // Глубина — вдоль нормали стекла (z комнаты).
        (c, Some(-p.z))
    }
}

/// Точек в снимке коробки комнаты.
pub const BOX_PHOTO: u32 = 256;

/// Окна сцены для рисования: места, способы и готовые снимки (`bakes` — по одному на
/// окно, `None` — ещё снимается).
pub fn draws(
    interiors: &[Interior],
    bakes: &[Option<Arc<RoomBake>>],
) -> Vec<reyvec_interior::draw::InteriorDraw> {
    interiors
        .iter()
        .enumerate()
        .filter_map(|(i, w)| {
            let room = w.room.as_ref().ok()?;
            let e = room.entry();
            let (right, up) = w.entry.axes();
            Some(reyvec_interior::draw::InteriorDraw {
                center: Vec3::from(w.entry.at),
                right,
                up,
                size: e.size(),
                pane: e.pane(),
                method: w.entry.method.to_draw(),
                light: w.entry.light,
                mirror: w.entry.mirror,
                blinds: w.entry.blinds,
                bake: bakes.get(i).cloned().flatten(),
            })
        })
        .collect()
}

/// Что снимать: комната и размеры снимков.
#[derive(Clone)]
pub struct RoomInput {
    pub room: Arc<SdfRoom>,
    /// Точек в снимке коробки (квадрат).
    pub photo: u32,
}

/// Снимки комнаты — производная хранилища файлов (Ар.4в).
pub struct RoomBakeDerive;

impl reyvec_assets::Derive for RoomBakeDerive {
    type Input = RoomInput;
    type Out = RoomBake;

    fn key(&self, input: &RoomInput) -> u64 {
        let e = input.room.entry();
        reyvec_assets::stable_hash_of(&(
            "снимки комнаты",
            input.room.fingerprint(),
            input.photo,
            e.view(),
            e.eye().to_bits(),
        ))
    }

    fn derive(&self, input: &RoomInput) -> Option<RoomBake> {
        let e = input.room.entry();
        Some(bake_room(
            input.room.as_ref(),
            e.pane(),
            e.eye(),
            e.view(),
            input.photo,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use reyvec_interior::Scene;

    const ROOM: &str = r#"(
        format: "reyvec-space", version: 1,
        materials: [
            (name: "стена", color: (0.6, 0.57, 0.5)),
            (name: "пол", color: (0.3, 0.2, 0.12)),
            (name: "стол", color: (0.05, 0.1, 0.4)),
        ],
        lamps: [(at: (1.5, 2.6, -2.0), color: (1.0, 0.9, 0.8), power: 6.0, range: 8.0)],
        objects: [
            (name: "пол", material: "пол", shape: Box(size: (3, 0.1, 4)), at: (1.5, -0.05, -2)),
            (name: "потолок", material: "стена", shape: Box(size: (3, 0.1, 4)), at: (1.5, 3.05, -2)),
            (name: "зад", material: "стена", shape: Box(size: (3, 3, 0.1)), at: (1.5, 1.5, -4.05)),
            (name: "лево", material: "стена", shape: Box(size: (0.1, 3, 4)), at: (-0.05, 1.5, -2)),
            (name: "право", material: "стена", shape: Box(size: (0.1, 3, 4)), at: (3.05, 1.5, -2)),
            (name: "стол", material: "стол", shape: Box(size: (1, 0.8, 0.6)), at: (1.5, 0.4, -2)),
        ],
        room: (size: (3, 3, 4), window: (min: (0.8, 0.9), size: (1.4, 1.6))),
    )"#;

    #[test]
    fn room_from_scene_sees_walls_and_table() {
        let scene = SpaceScene::parse(ROOM).expect("сцена");
        let room = SdfRoom::from_scene(&scene).expect("комната");
        assert_eq!(room.entry().view(), [200, 224]);
        assert_eq!(room.entry().eye(), 1.5);
        // Прямо вглубь через середину окна по высоте стола — стол в 1,7 м.
        let (c, z) = room.look(Vec3::new(1.5, 0.5, 0.0), Vec3::Z);
        let z = z.expect("попал");
        assert!((z - 1.7).abs() < 0.01, "стол на {z}");
        assert!(c.z > c.x, "стол синий: {c}");
        // Выше стола — задняя стена в 4 м.
        let (_, z) = room.look(Vec3::new(1.5, 2.0, 0.0), Vec3::Z);
        assert!((z.unwrap() - 4.0).abs() < 0.01);
        // Лампа светит: стена под лампой светлее угла у окна.
        let (lit, _) = room.look(Vec3::new(1.5, 1.5, 0.0), Vec3::new(0.0, 1.0, 1.0));
        let (dark, _) = room.look(Vec3::new(0.1, 0.1, 0.0), Vec3::new(-1.0, 0.0, 0.05));
        assert!(lit.length() > dark.length(), "{lit} против {dark}");
    }

    #[test]
    fn same_room_same_key() {
        use reyvec_assets::Derive;
        let a = SdfRoom::from_scene(&SpaceScene::parse(ROOM).unwrap()).unwrap();
        let b = SdfRoom::from_scene(&SpaceScene::parse(ROOM).unwrap()).unwrap();
        let other = ROOM.replace("(0.05, 0.1, 0.4)", "(0.4, 0.05, 0.05)");
        let c = SdfRoom::from_scene(&SpaceScene::parse(&other).unwrap()).unwrap();
        let key = |r: SdfRoom| {
            RoomBakeDerive.key(&RoomInput {
                room: Arc::new(r),
                photo: 256,
            })
        };
        let (ka, kb, kc) = (key(a), key(b), key(c));
        assert_eq!(ka, kb);
        assert_ne!(ka, kc, "другой цвет стола — другие снимки");
    }

    #[test]
    fn level_reads_interiors() {
        let text = r#"(
            format: "reyvec-space", version: 1,
            materials: [], lamps: [], objects: [],
            interiors: [
                (room: "rooms/kvartira.rspace", at: (3, 4.6, 0.004)),
                (room: "rooms/magazin.rspace", at: (0, 1.7, 0), turn: 90, method: Views, mirror: true, blinds: 0.3),
            ],
        )"#;
        let scene = SpaceScene::parse(text).expect("сцена");
        assert_eq!(scene.interiors.len(), 2);
        assert_eq!(scene.interiors[0].entry.method, InteriorMethod::Auto);
        assert!(scene.interiors[0].room.is_err(), "файла комнаты нет");
        assert_eq!(scene.interiors[0].entry.light, 1.0);
        let (right, _) = scene.interiors[1].entry.axes();
        assert!((right - Vec3::NEG_Z).length() < 1e-6, "{right}");
        let bad = text.replace("blinds: 0.3", "blinds: 3");
        assert!(SpaceScene::parse(&bad).unwrap_err().contains("blinds"));
    }
}
