//! Кадр сцены «3D» для рисования (Ар.5д): формы, лампы, модели и их места, экраны в
//! мире, значки. Это простые данные: их собирает мир игры (`reyvec-space`), читает
//! графика (`reyvec-gpu`). Файлов сцены здесь нет.

use glam::{Vec2, Vec3};
use reyvec_sdf::shape3d::{Lamp3, Shape3};
use serde::Deserialize;

/// Камера сцены в файле: где глаз и куда смотрит.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CameraEntry {
    pub eye: [f32; 3],
    pub look_at: [f32; 3],
}

/// Модель в один момент: треугольники в мире и номер материала.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MeshFrame {
    pub triangles: Vec<[Vec3; 3]>,
    pub material: u32,
    /// Нормали вершин тех же треугольников (в мире, 8.14б). Пусто — грани плоские.
    pub normals: Vec<[Vec3; 3]>,
    /// Точки текстуры вершин тех же треугольников (8.14б2). Пусто — без текстуры.
    pub uvs: Vec<[Vec2; 3]>,
}

/// Экран интерфейса в мире (И.7): какой экран `ui/<ui>.rui`, в картинку какого размера и
/// какая текстура сцены (номер в `SpaceScene::textures` плюс 1, как
/// `Material3::texture`) его показывает.
#[derive(Clone, Debug, PartialEq)]
pub struct WorldScreen {
    /// Экран `ui/<ui>.rui`.
    pub ui: String,
    /// Имя живого экрана (данные, прокрутка, нажатия): у каждого экрана в мире своё —
    /// `ui`, `ui#2`…; у общих (`shared`) — `ui`. По нему игра держит экраны, а видеокарта
    /// кладёт картинку на стекло. Файл по имени — [`screen_file`].
    pub key: String,
    /// Один экран на все общие с тем же `ui`.
    pub shared: bool,
    pub pixels: [u32; 2],
    pub texture: u32,
    /// Номер модели экрана в сцене: где он стоит и как повёрнут (для мыши, И.7б).
    pub mesh: usize,
    /// Ширина и высота экрана, м.
    pub size: [f32; 2],
    /// Середина стекла в координатах модели (у монитора — перед корпусом).
    pub center: Vec3,
}

/// Где стоит экран в мире и куда смотрит (И.7в).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScreenFace {
    /// Середина экрана.
    pub center: Vec3,
    /// Куда смотрит лицо экрана (длина 1).
    pub normal: Vec3,
    /// Верх экрана (длина 1).
    pub up: Vec3,
    /// Ширина и высота, м.
    pub size: [f32; 2],
}

/// Модель кадра, треугольники которой лежат на видеокарте (С.9е): её части в
/// координатах модели (одни на все кадры и на все такие же модели) и место.
#[derive(Clone, Debug)]
pub struct ModelPlace {
    pub parts: std::sync::Arc<Vec<MeshFrame>>,
    /// Шар каждой части в координатах модели (середина, радиус): посчитан при загрузке.
    pub bounds: std::sync::Arc<Vec<(Vec3, f32)>>,
    /// Поворот (без увеличения: размер уже в частях).
    pub rot: glam::Mat3,
    pub at: Vec3,
    /// Рисовать только части с номерами от первого до второго, не включая его (Фб.2в:
    /// купы листвы — три подробности в одних частях, кадр выбирает одну; С.9п: упрощённые
    /// версии модели из файла). `None` — все части.
    pub only: Option<(usize, usize)>,
}

impl PartialEq for ModelPlace {
    /// Части сравниваются по адресу: сравнивать сотни тысяч треугольников каждый кадр —
    /// то самое, от чего ушли.
    fn eq(&self, other: &Self) -> bool {
        std::sync::Arc::ptr_eq(&self.parts, &other.parts)
            && self.rot == other.rot
            && self.at == other.at
            && self.only == other.only
    }
}

impl ModelPlace {
    /// Шар части `k` в мире (середина, радиус).
    pub fn part_sphere(&self, k: usize) -> Option<(Vec3, f32)> {
        if self.only.is_some_and(|(a, b)| k < a || k >= b) {
            return None;
        }
        let &(c, r) = self.bounds.get(k)?;
        Some((self.at + self.rot * c, r))
    }

    /// Части в мире — для тех, кому нужны сами треугольники на процессоре (луч до
    /// экрана, зеркала, тесты). Каждый кадр так не делается.
    pub fn world(&self) -> impl Iterator<Item = MeshFrame> + '_ {
        let only = self.only;
        self.parts
            .iter()
            .enumerate()
            .filter(move |(k, _)| only.is_none_or(|(a, b)| (a..b).contains(k)))
            .map(|(_, p)| MeshFrame {
                triangles: p
                    .triangles
                    .iter()
                    .map(|t| t.map(|v| self.at + self.rot * v))
                    .collect(),
                material: p.material,
                normals: p.normals.iter().map(|t| t.map(|n| self.rot * n)).collect(),
                uvs: p.uvs.clone(),
            })
    }
}

/// Что сцена «3D» рисует в один момент.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SpaceFrame {
    pub shapes: Vec<Shape3>,
    pub lamps: Vec<Lamp3>,
    /// Полигональные модели и их заменители для теней (7.6ж): треугольники в мире,
    /// собранные в этом кадре.
    pub meshes: Vec<MeshFrame>,
    /// Модели, треугольники которых уже на видеокарте (С.9е): только места.
    pub models: Vec<ModelPlace>,
    pub proxies: Vec<Shape3>,
    /// По одному на `proxies`: заменитель ли это модели, чьи треугольники лежат на
    /// видеокарте (`models`). Тени моделей через RT-ядра (Тр.1б) такие заменители
    /// убирают: тень дают сами треугольники. Пусто — таких нет.
    pub proxy_on_gpu: Vec<bool>,
    /// Светящиеся предметы без теней (2.5D-вид, 7.9б): глаз их видит, тени и затенение
    /// в углах — нет.
    pub glows: Vec<Shape3>,
    /// Неподвижен ли предмет (8.8б): по одному на `shapes`, потом по одному на `proxies`.
    /// Пусто — не известно (всё считается движущимся). Неподвижное сетка отсева
    /// раскладывает один раз ([`reyvec_sdf::grid3d::GridCache`]).
    pub still: Vec<bool>,
    /// Земля картой высот для лучей (10.14): раздел сцены для видеокарты, один на все кадры.
    pub terrain: Option<std::sync::Arc<reyvec_terrain::TerrainRays>>,
    /// Текущая вода (10.20): карта верха воды для лучей от потока логики (её ставит
    /// рисование, сцена сама не знает).
    pub flow: Option<std::sync::Arc<reyvec_terrain::TerrainRays>>,
}

/// Модель сцены для интерфейса над ней (И.9б): имя из файла и середина её верха в мире.
#[derive(Clone, Debug, PartialEq)]
pub struct ModelTop {
    pub name: String,
    pub top: Vec3,
}

/// Отрезок луча ближе этого к концу не проверяется: точка значка может касаться самой
/// модели.
pub const CLEAR_END: f32 = 0.05;

/// Насколько выше точки значка второй луч [`Sight::mark_seen`].
const MARK_SPAN: f32 = 0.35;

/// Что загораживает значки кадра (И.9б): формы кадра и заменители моделей для теней с
/// шарами, в которых они целиком. Шары считаются один раз на кадр, а не на луч.
/// Треугольники моделей не проверяются: значку точности заменителя хватает, а так
/// быстрее. Светящееся без теней ([`SpaceFrame::glows`]) не загораживает.
pub struct Sight<'a> {
    /// Формы и их шары (нет шара — форма без края).
    pub shapes: Vec<(&'a Shape3, Option<(Vec3, f32)>)>,
}

impl SpaceFrame {
    /// Все модели кадра треугольниками в мире: собранные в кадре ([`Self::meshes`]),
    /// потом модели с видеокарты ([`Self::models`]). Для процессора — дорого у больших
    /// моделей, каждый кадр не звать.
    pub fn world_meshes(&self) -> Vec<MeshFrame> {
        let mut out = self.meshes.clone();
        for m in &self.models {
            out.extend(m.world());
        }
        out
    }

    /// Что загораживает значки этого кадра (И.9б).
    pub fn sight(&self) -> Sight<'_> {
        Sight {
            shapes: self
                .shapes
                .iter()
                .chain(&self.proxies)
                .map(|s| (s, s.bounds()))
                .collect(),
        }
    }
}

impl Sight<'_> {
    /// Виден ли значок в точке `point` из точки камеры `eye`: виден, если до камеры
    /// доходит луч из самой точки или из точки чуть выше. Так тонкая труба, прошедшая
    /// ровно перед точкой, значок не прячет, а стена и колонна — прячут.
    pub fn mark_seen(&self, point: Vec3, eye: Vec3) -> bool {
        self.clear_between(point, eye) || self.clear_between(point + Vec3::Y * MARK_SPAN, eye)
    }

    /// Ничто не встаёт между точками `from` и `to`.
    pub fn clear_between(&self, from: Vec3, to: Vec3) -> bool {
        let span = to - from;
        let reach = span.length() - CLEAR_END;
        if reach <= 0.0 {
            return true;
        }
        let dir = span / span.length();
        // Сначала шары, в которых формы целиком: до отрезка дотягиваются немногие.
        let near: Vec<&(&Shape3, Option<(Vec3, f32)>)> = self
            .shapes
            .iter()
            .filter(|(_, b)| match b {
                Some((c, r)) => {
                    let t = (*c - from).dot(dir).clamp(0.0, reach);
                    (from + dir * t).distance_squared(*c) <= r * r
                }
                None => true,
            })
            .collect();
        if near.is_empty() {
            return true;
        }
        let mut t = 0.0;
        for _ in 0..128 {
            if t >= reach {
                return true;
            }
            let p = from + dir * t;
            let d = Self::nearest(&near, p);
            if d < 0.002 {
                return false;
            }
            t += d;
        }
        // Шагов не хватило (луч скользит вдоль стены) — считаем видимым.
        true
    }

    /// Шаг луча из точки `p`: наименьшее расстояние до форм `near`. Форма, до чьего шара
    /// дальше уже найденного, не считается: до неё самой не ближе, чем до шара, и шаг
    /// остаётся безопасным. В Bistro (1296 моделей) на луч приходятся десятки больших
    /// форм, и полный перебор на каждом шаге стоил 4 мс процессора на 16 лучей (5080);
    /// в контейнере на сцене из 1300 моделей 200 лучей — 81 мс → 27 мс.
    fn nearest(near: &[&(&Shape3, Option<(Vec3, f32)>)], p: Vec3) -> f32 {
        let mut best = f32::INFINITY;
        for (s, b) in near {
            if let Some((c, r)) = b
                && p.distance(*c) - r >= best
            {
                continue;
            }
            best = best.min(s.distance(p));
        }
        best
    }
}

impl SpaceFrame {
    /// Убирает из кадра свет ламп с номерами `lamps` (Ур.13б: их часть далеко).
    pub fn remove_lamps(&mut self, lamps: &[usize]) {
        if lamps.is_empty() {
            return;
        }
        let mut i = 0;
        self.lamps.retain(|_| {
            i += 1;
            !lamps.contains(&(i - 1))
        });
    }

    /// Убирает из кадра формы предметов с номерами `objects` (С.6: спрятанное
    /// скриптом): ни глаз, ни тени их не видят. Звать сразу после
    /// `SpaceScene::frame_with`, пока формы идут в порядке предметов файла. Какие
    /// формы убраны — в ответе (по старым номерам), чтобы тот, кто держит что-то на
    /// каждую форму, убрал то же.
    pub fn remove_objects(&mut self, objects: &[usize]) -> Vec<bool> {
        let mut gone = vec![false; self.shapes.len()];
        for &o in objects {
            if let Some(g) = gone.get_mut(o) {
                *g = true;
            }
        }
        if !gone.iter().any(|&g| g) {
            return gone;
        }
        if self.still.len() == self.shapes.len() + self.proxies.len() {
            let mut i = 0;
            self.still.retain(|_| {
                i += 1;
                !gone.get(i - 1).copied().unwrap_or(false)
            });
        } else {
            self.still.clear();
        }
        let mut i = 0;
        self.shapes.retain(|_| {
            i += 1;
            !gone[i - 1]
        });
        gone
    }

    /// Формы с `hide[i] == true` глаз больше не видит (8.20б): их рисуют сетки, а тени и
    /// затенение в углах по-прежнему считаются по формам — они переходят в заменители
    /// (`proxies`, только тени). Флаги неподвижности переезжают вместе с ними.
    pub fn hide_from_eye(&mut self, hide: &[bool]) {
        if !hide.iter().any(|&h| h) {
            return;
        }
        let hidden = |i: usize| hide.get(i).copied().unwrap_or(false);
        let with_still = self.still.len() == self.shapes.len() + self.proxies.len();
        let (shapes, proxies) = (self.shapes.len(), self.proxies.len());
        let mut kept = Vec::with_capacity(shapes);
        let mut moved = Vec::new();
        let mut still_kept = Vec::new();
        let mut still_moved = Vec::new();
        for (i, shape) in std::mem::take(&mut self.shapes).into_iter().enumerate() {
            let still = with_still && self.still[i];
            if hidden(i) {
                moved.push(shape);
                still_moved.push(still);
            } else {
                kept.push(shape);
                still_kept.push(still);
            }
        }
        // Ушедшие формы — сразу за оставшимися, до прежних заменителей (моделей): номер
        // предмета тот же, что у лучей, а от него зависит случайное число детали
        // сплошного материала (`part_key`). Иначе с моделью в сцене рисунок у всех досок
        // в «треугольниках» был другим, чем лучами.
        self.shapes = kept;
        if self.proxy_on_gpu.len() == proxies {
            let mut on_gpu = vec![false; moved.len()];
            on_gpu.append(&mut self.proxy_on_gpu);
            self.proxy_on_gpu = on_gpu;
        }
        moved.append(&mut self.proxies);
        self.proxies = moved;
        if with_still {
            let old_proxies = self.still[shapes..shapes + proxies].to_vec();
            self.still = still_kept;
            self.still.extend(still_moved);
            self.still.extend(old_proxies);
        }
    }
}
