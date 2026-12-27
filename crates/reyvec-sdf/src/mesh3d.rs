//! Полигональные модели в сцене «3D» (опыт совмещения, этап 7.6ж): треугольники рядом с
//! формами SDF в одном кадре.
//!
//! Модель рисуется растеризацией (проход «полигоны 3D») в тот же буфер геометрии, что и
//! лучи, поэтому свет, тени и затенение в углах для неё те же. Сама модель в поле
//! расстояний не участвует: тень от неё бросает невидимый «заменитель» — простая форма
//! SDF чуть внутри модели. Так делает Unreal: у полигональной модели есть своё поле
//! расстояний только для теней и затенения. С 8.15 заменитель — «кирпич поля»
//! ([`crate::brick3d`]); прежний из плоскостей граней ([`Mesh3::shadow_proxy`]) остался
//! для сравнения на панели.
//!
//! Встроенные модели — простые выпуклые многогранники, собранные кодом; модели из файлов
//! glTF читает [`crate::model3d`] (8.14). Грани плоские: нормаль пиксельный шейдер берёт из наклона
//! соседних точек, вершинам нормали не нужны.

use glam::Vec3;
use serde::Deserialize;

use crate::shape3d::Shape3;

/// Многогранник с плоскими гранями. Середина — в начале его координат.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub enum Mesh3 {
    /// Шар из треугольников: икосаэдр, грани которого `detail` раз поделены на 4
    /// (0 — 20 граней, 1 — 80, 2 — 320, больше 3 не бывает).
    Icosphere {
        radius: f32,
        #[serde(default)]
        detail: u32,
    },
    /// Коробка: ширина, высота, глубина.
    Block { size: [f32; 3] },
    /// Купы (Фб.2в, листва деревьев): много шаров одной сеткой, каждый `(x, y, z,
    /// радиус)`, с гладкими нормалями. `detail` — как у [`Mesh3::Icosphere`]; сцена
    /// берёт подробнее для близкой модели ([`Mesh3::clumps_detail_for`]).
    Clumps {
        spheres: Vec<[f32; 4]>,
        #[serde(default = "two")]
        detail: u32,
    },
    /// Кристалл: две пирамиды основаниями друг к другу, `sides` граней по кругу.
    Crystal {
        radius: f32,
        height: f32,
        sides: u32,
    },
    /// Модель из файла glTF (8.14): путь от папки файла сцены, `scale` — во сколько раз
    /// увеличить. Треугольники читает файл сцены ([`crate::model3d::load`]), а не
    /// [`Mesh3::triangles`].
    Model {
        file: String,
        #[serde(default = "one")]
        scale: f32,
    },
    /// Экран интерфейса в мире (И.7): плоский прямоугольник `size` (ширина, высота в
    /// метрах), лицом к +Z. На нём рисуется экран `ui/<ui>.rui` в картинку `pixels`
    /// (ширина, высота в точках; (0, 0) — по размеру, 1024 по длинной стороне). `glow` —
    /// сколько экран светится сам (0 — только отражает свет, как бумага). У каждого экрана
    /// свой живой экран — данные, прокрутка, нажатия; `shared: true` — один общий на
    /// все экраны сцены с тем же `ui` и `shared`.
    Screen {
        ui: String,
        size: [f32; 2],
        #[serde(default)]
        pixels: [u32; 2],
        #[serde(default = "one")]
        glow: f32,
        #[serde(default)]
        shared: bool,
    },
    /// Монитор — готовая заготовка для уровня: корпус с рамкой, на нём экран
    /// `ui/<ui>.rui` (стекло `size`, ширина и высота в метрах) и, если `stand`, ножка с
    /// подставкой. `pixels`, `glow` и `shared` — как у [`Mesh3::Screen`]. Пустой `ui` — монитор
    /// выключен (тёмное стекло). Начало координат — под подставкой, на том, на чём он
    /// стоит (без подставки — середина экрана: так его вешают на стену); лицом к +Z.
    /// Корпус — материал модели, без него тёмный пластик.
    Monitor {
        #[serde(default)]
        ui: String,
        #[serde(default = "monitor_size")]
        size: [f32; 2],
        #[serde(default)]
        pixels: [u32; 2],
        #[serde(default = "one")]
        glow: f32,
        #[serde(default = "yes")]
        stand: bool,
        #[serde(default)]
        shared: bool,
    },
}

fn one() -> f32 {
    1.0
}

fn yes() -> bool {
    true
}

/// Стекло монитора по умолчанию: 0,6 × 0,34 м — 27 дюймов, 16:9.
fn monitor_size() -> [f32; 2] {
    [0.6, 0.34]
}

/// Как стекло отстоит от лица корпуса монитора, м: чуть впереди, чтобы не мерцало.
const MONITOR_GLASS_GAP: f32 = 0.002;

/// Корпус монитора (замкнутые коробки, не заходящие друг в друга) и середина стекла.
fn monitor(size: [f32; 2], stand: bool) -> (Vec<[Vec3; 3]>, Vec3) {
    let (w, h) = (size[0].max(0.01), size[1].max(0.01));
    let rim = (w.min(h) * 0.05).clamp(0.008, 0.04);
    let depth = (w.max(h) * 0.06).clamp(0.02, 0.08);
    let case = Vec3::new(w + 2.0 * rim, h + 2.0 * rim, depth);
    let boxed = |center: Vec3, size: Vec3| -> Vec<[Vec3; 3]> {
        block(size * 0.5)
            .into_iter()
            .map(|t| t.map(|p| p + center))
            .collect()
    };
    if !stand {
        return (
            boxed(Vec3::ZERO, case),
            Vec3::new(0.0, 0.0, depth * 0.5 + MONITOR_GLASS_GAP),
        );
    }
    // Подставка: плоская плита на полу, над ней ножка за корпусом до его середины.
    let foot = Vec3::new(
        (case.x * 0.4).clamp(0.12, 0.5),
        (h * 0.04).clamp(0.01, 0.03),
        (depth * 4.0).clamp(0.12, 0.3),
    );
    let lift = foot.y + (h * 0.3).clamp(0.04, 0.3);
    let mid = lift + case.y * 0.5;
    let neck = Vec3::new(
        (case.x * 0.08).clamp(0.03, 0.12),
        mid - foot.y,
        (depth * 0.6).max(0.015),
    );
    let neck_z = -depth * 0.5 - neck.z * 0.5;
    let mut out = boxed(Vec3::new(0.0, mid, 0.0), case);
    out.extend(boxed(Vec3::new(0.0, foot.y + neck.y * 0.5, neck_z), neck));
    out.extend(boxed(Vec3::new(0.0, foot.y * 0.5, neck_z), foot));
    (out, Vec3::new(0.0, mid, depth * 0.5 + MONITOR_GLASS_GAP))
}

/// Прямоугольник `size` в плоскости z = 0 с серединой в `center`, лицом к +Z.
fn glass(size: [f32; 2], center: Vec3) -> Vec<[Vec3; 3]> {
    let (w, h) = (size[0] * 0.5, size[1] * 0.5);
    let p = |x: f32, y: f32| center + Vec3::new(x, y, 0.0);
    vec![
        [p(-w, -h), p(w, -h), p(w, h)],
        [p(-w, -h), p(w, h), p(-w, h)],
    ]
}

fn two() -> u32 {
    2
}

/// Купы ближе этого (м от глаза до края куп) — подробность 3, ближе [`CLUMPS_MID`] — 2,
/// дальше — 1.
/// Треугольники и нормали их вершин.
pub type Smooth = (Vec<[Vec3; 3]>, Vec<[Vec3; 3]>);

pub const CLUMPS_NEAR: f32 = 8.0;
pub const CLUMPS_MID: f32 = 25.0;

/// Больше граней на модель из файла не бывает (С.9е). Неподвижная по форме модель
/// (без скелета) лежит в памяти видеокарты с загрузки сцены, каждый кадр ей нужно
/// только место — поэтому предел большой. 262 144 треугольника — около 15 МБ видеопамяти.
pub const MAX_TRIANGLES: usize = 262_144;
/// Больше граней на модель, которая меняет форму каждый кадр (скелет, встроенные
/// многогранники, экраны): такие модели собираются на процессоре каждый кадр.
pub const MAX_POSED_TRIANGLES: usize = 16_384;

/// Предел граней модели из файла: со скелетом — [`MAX_POSED_TRIANGLES`], без —
/// [`MAX_TRIANGLES`].
pub fn triangle_limit(skeleton: bool) -> usize {
    if skeleton {
        MAX_POSED_TRIANGLES
    } else {
        MAX_TRIANGLES
    }
}
/// Заменитель с плоскостями граней — пока граней не больше этого, иначе шар внутри.
const MAX_PROXY_PLANES: usize = 32;

impl Mesh3 {
    /// Точки картинки у вершин [`Self::triangles`] экрана (И.7): (0, 0) — левый верхний
    /// угол, как у картинки интерфейса. У других видов пусто.
    pub fn screen_uvs(&self) -> Vec<[glam::Vec2; 3]> {
        if self.screen_glass().is_none() {
            return Vec::new();
        }
        let uv = glam::Vec2::new;
        vec![
            [uv(0.0, 1.0), uv(1.0, 1.0), uv(1.0, 0.0)],
            [uv(0.0, 1.0), uv(1.0, 0.0), uv(0.0, 0.0)],
        ]
    }

    /// Стекло экрана в координатах модели: середина и размер (ширина, высота, м). Есть у
    /// [`Self::Screen`] (середина в начале координат) и [`Self::Monitor`].
    pub fn screen_glass(&self) -> Option<(Vec3, [f32; 2])> {
        match *self {
            Self::Screen { size, .. } => Some((Vec3::ZERO, size)),
            Self::Monitor { size, stand, .. } => Some((monitor(size, stand).1, size)),
            _ => None,
        }
    }

    /// Треугольники стекла экрана (под [`Self::screen_uvs`]); у моделей без экрана пусто.
    pub fn glass_triangles(&self) -> Vec<[Vec3; 3]> {
        self.screen_glass()
            .map(|(center, size)| glass(size, center))
            .unwrap_or_default()
    }

    /// Треугольники модели в её координатах (обход против часовой стрелки снаружи). У
    /// монитора — только корпус (замкнутый), стекло — [`Self::glass_triangles`].
    pub fn triangles(&self) -> Vec<[Vec3; 3]> {
        match *self {
            Self::Icosphere { radius, detail } => icosphere(radius, detail.min(3)),
            Self::Block { size } => block(Vec3::from(size) * 0.5),
            Self::Clumps {
                ref spheres,
                detail,
            } => clumps(spheres, detail).0,
            Self::Crystal {
                radius,
                height,
                sides,
            } => crystal(radius, height * 0.5, sides.clamp(3, 24)),
            Self::Model { .. } => Vec::new(),
            Self::Screen { size, .. } => glass(size, Vec3::ZERO),
            Self::Monitor { size, stand, .. } => monitor(size, stand).0,
        }
    }

    /// Купы с подробностью `detail` (больше [`MAX_POSED_TRIANGLES`] граней не выйдет:
    /// подробность снижается) — треугольники и гладкие нормали вершин. У других видов —
    /// `None`.
    pub fn clumps_at(&self, detail: u32) -> Option<Smooth> {
        let Self::Clumps { spheres, .. } = self else {
            return None;
        };
        let mut d = detail.min(3);
        while d > 0 && spheres.len() * 20 * 4usize.pow(d) > MAX_POSED_TRIANGLES {
            d -= 1;
        }
        Some(clumps(spheres, d))
    }

    /// Подробность куп для глаза на расстоянии `distance` от их края.
    pub fn clumps_detail_for(distance: f32) -> u32 {
        if distance < CLUMPS_NEAR {
            3
        } else if distance < CLUMPS_MID {
            2
        } else {
            1
        }
    }

    /// Невидимая форма SDF чуть внутри модели: бросает за неё тень и затеняет углы.
    /// Внутри, а не впритык, — чтобы луч тени с поверхности самой модели не начинался в
    /// заменителе и модель не затеняла сама себя. Пока плоскостей граней немного —
    /// пересечение полупространств (точная выпуклая форма), иначе шар внутри.
    pub fn shadow_proxy(&self) -> Shape3 {
        if matches!(self, Self::Screen { .. }) {
            return Shape3::Sphere { radius: 0.0 };
        }
        convex_proxy(&self.triangles()).unwrap_or(Shape3::Sphere { radius: 0.0 })
    }
}

/// Заменитель для выпуклого многогранника с серединой в начале координат (7.6ж, для
/// моделей из файлов — 8.14): пересечение полупространств граней, сдвинутых внутрь на 3 %
/// размера, а если плоскостей больше [`MAX_PROXY_PLANES`] — шар внутри. Нормаль грани
/// берётся от середины наружу, так что обход треугольников не важен. `None` — у формы
/// нет объёма (плоская или пустая).
pub(crate) fn convex_proxy(triangles: &[[Vec3; 3]]) -> Option<Shape3> {
    let mut planes: Vec<(Vec3, f32)> = Vec::new();
    let mut outer = 0.0f32;
    for t in triangles {
        let mut n = (t[1] - t[0]).cross(t[2] - t[0]).normalize_or_zero();
        if n == Vec3::ZERO {
            continue;
        }
        if n.dot(t[0]) < 0.0 {
            n = -n;
        }
        let d = n.dot(t[0]);
        // Когда плоскостей уже больше предела, ответ — шар внутри: нужны только
        // ближняя плоскость и дальняя вершина, а не поиск повторов (он квадратичный).
        if planes.len() > MAX_PROXY_PLANES
            || !planes
                .iter()
                .any(|(m, e)| m.dot(n) > 0.9999 && (e - d).abs() < 1e-4)
        {
            planes.push((n, d));
        }
        outer = t.iter().fold(outer, |o, v| o.max(v.length()));
    }
    let inner = planes.iter().map(|p| p.1).fold(f32::INFINITY, f32::min);
    let inset = 0.03 * outer;
    if !inner.is_finite() || inner <= inset {
        return None;
    }
    if planes.len() > MAX_PROXY_PLANES {
        return Some(Shape3::Sphere {
            radius: inner - inset,
        });
    }
    // Шар снаружи — граница для отсева (у плоскостей её нет), форму он не меняет.
    let mut shapes = vec![Shape3::Sphere { radius: outer }];
    shapes.extend(planes.iter().map(|&(n, d)| Shape3::Plane {
        normal: n.to_array(),
        offset: d - inset,
    }));
    Some(Shape3::Intersect {
        shapes,
        smooth: 0.0,
    })
}

/// Купы: шары-икосаэдры подробности `detail` и нормали от середины каждого шара.
fn clumps(spheres: &[[f32; 4]], detail: u32) -> Smooth {
    let unit = icosphere(1.0, detail.min(3));
    let mut tris = Vec::with_capacity(unit.len() * spheres.len());
    let mut normals = Vec::with_capacity(unit.len() * spheres.len());
    for &[x, y, z, r] in spheres {
        let c = Vec3::new(x, y, z);
        for t in &unit {
            tris.push(t.map(|v| c + v * r));
            normals.push(*t);
        }
    }
    (tris, normals)
}

fn icosphere(radius: f32, detail: u32) -> Vec<[Vec3; 3]> {
    let g = (1.0 + 5f32.sqrt()) * 0.5;
    let v = [
        Vec3::new(-1.0, g, 0.0),
        Vec3::new(1.0, g, 0.0),
        Vec3::new(-1.0, -g, 0.0),
        Vec3::new(1.0, -g, 0.0),
        Vec3::new(0.0, -1.0, g),
        Vec3::new(0.0, 1.0, g),
        Vec3::new(0.0, -1.0, -g),
        Vec3::new(0.0, 1.0, -g),
        Vec3::new(g, 0.0, -1.0),
        Vec3::new(g, 0.0, 1.0),
        Vec3::new(-g, 0.0, -1.0),
        Vec3::new(-g, 0.0, 1.0),
    ]
    .map(|p| p.normalize());
    const FACES: [[usize; 3]; 20] = [
        [0, 11, 5],
        [0, 5, 1],
        [0, 1, 7],
        [0, 7, 10],
        [0, 10, 11],
        [1, 5, 9],
        [5, 11, 4],
        [11, 10, 2],
        [10, 7, 6],
        [7, 1, 8],
        [3, 9, 4],
        [3, 4, 2],
        [3, 2, 6],
        [3, 6, 8],
        [3, 8, 9],
        [4, 9, 5],
        [2, 4, 11],
        [6, 2, 10],
        [8, 6, 7],
        [9, 8, 1],
    ];
    let mut tris: Vec<[Vec3; 3]> = FACES.iter().map(|f| f.map(|i| v[i])).collect();
    for _ in 0..detail {
        tris = tris
            .iter()
            .flat_map(|&[a, b, c]| {
                let (ab, bc, ca) = (
                    (a + b).normalize(),
                    (b + c).normalize(),
                    (c + a).normalize(),
                );
                [[a, ab, ca], [b, bc, ab], [c, ca, bc], [ab, bc, ca]]
            })
            .collect();
    }
    tris.iter().map(|t| t.map(|p| p * radius)).collect()
}

fn block(h: Vec3) -> Vec<[Vec3; 3]> {
    let mut out = Vec::new();
    // Каждая грань: ось, знак; два треугольника против часовой стрелки снаружи.
    for axis in 0..3 {
        for sign in [-1.0f32, 1.0] {
            let n = Vec3::AXES[axis] * sign;
            let u = Vec3::AXES[(axis + 1) % 3];
            let w = Vec3::AXES[(axis + 2) % 3];
            let (u, w) = if sign > 0.0 { (u, w) } else { (w, u) };
            let corner = |a: f32, b: f32| (n + u * a + w * b) * h;
            let q = [
                corner(-1.0, -1.0),
                corner(1.0, -1.0),
                corner(1.0, 1.0),
                corner(-1.0, 1.0),
            ];
            out.push([q[0], q[1], q[2]]);
            out.push([q[0], q[2], q[3]]);
        }
    }
    out
}

fn crystal(radius: f32, half: f32, sides: u32) -> Vec<[Vec3; 3]> {
    let (top, bottom) = (Vec3::Y * half, -Vec3::Y * half);
    let ring = |i: u32| {
        let a = std::f32::consts::TAU * i as f32 / sides as f32;
        Vec3::new(a.cos() * radius, 0.0, -a.sin() * radius)
    };
    let mut out = Vec::new();
    for i in 0..sides {
        let (a, b) = (ring(i), ring(i + 1));
        out.push([a, b, top]);
        out.push([b, a, bottom]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shape3d::compile;

    /// Монитор (заготовка уровня): стоит подставкой на полу, стекло — перед корпусом
    /// и внутри его рамки, без подставки середина стекла — в начале координат.
    #[test]
    fn monitor_stands_on_floor_with_glass_in_front() {
        let m: Mesh3 = ron::from_str(r#"Monitor(ui: "main")"#).unwrap();
        let (center, size) = m.screen_glass().unwrap();
        assert_eq!(size, [0.6, 0.34]);
        let body = m.triangles();
        let lo = body
            .iter()
            .flatten()
            .fold(Vec3::splat(f32::MAX), |a, p| a.min(*p));
        let hi = body
            .iter()
            .flatten()
            .fold(Vec3::splat(f32::MIN), |a, p| a.max(*p));
        assert!(lo.y.abs() < 1e-6, "подставка на полу: {lo}");
        // Плита подставки выходит вперёд под экраном; корпус (выше неё) — за стеклом.
        let case_front = body
            .iter()
            .flatten()
            .filter(|p| p.y > 0.05)
            .fold(f32::MIN, |a, p| a.max(p.z));
        assert!(
            center.z > case_front,
            "стекло впереди корпуса: {center} {case_front}"
        );
        assert!(
            center.y - size[1] * 0.5 > 0.04,
            "экран над подставкой: {center}"
        );
        assert!(hi.x >= size[0] * 0.5 && hi.y >= center.y + size[1] * 0.5);
        let glass = m.glass_triangles();
        assert_eq!(glass.len(), 2);
        assert_eq!(m.screen_uvs().len(), 2);
        assert!(
            glass
                .iter()
                .flatten()
                .all(|p| (p.z - center.z).abs() < 1e-6)
        );
        // Без подставки — на стену: середина стекла посередине корпуса.
        let wall: Mesh3 =
            ron::from_str(r#"Monitor(ui: "main", size: (1.0, 0.5), stand: false)"#).unwrap();
        let (c, _) = wall.screen_glass().unwrap();
        assert!(c.x.abs() < 1e-6 && c.y.abs() < 1e-6 && c.z > 0.0);
        assert_eq!(wall.triangles().len(), 12);
    }

    fn kinds() -> Vec<Mesh3> {
        vec![
            Mesh3::Icosphere {
                radius: 0.8,
                detail: 0,
            },
            Mesh3::Icosphere {
                radius: 0.8,
                detail: 2,
            },
            Mesh3::Block {
                size: [1.0, 0.5, 2.0],
            },
            Mesh3::Crystal {
                radius: 0.4,
                height: 1.6,
                sides: 6,
            },
        ]
    }

    /// Грани смотрят наружу: нормаль по обходу направлена от середины.
    #[test]
    fn faces_point_outward() {
        for m in kinds() {
            for t in m.triangles() {
                let n = (t[1] - t[0]).cross(t[2] - t[0]);
                let mid = (t[0] + t[1] + t[2]) / 3.0;
                assert!(n.dot(mid) > 0.0, "{m:?}: грань внутрь");
            }
        }
    }

    /// Заменитель лежит внутри модели: вершины модели снаружи заменителя, а середина
    /// внутри. Иначе модель затеняла бы сама себя.
    #[test]
    fn proxy_is_inside_the_mesh() {
        for m in kinds() {
            let proxy = compile(&m.shadow_proxy()).unwrap();
            assert!(proxy.bounds.is_some(), "{m:?}: заменитель без границы");
            assert!(proxy.distance(Vec3::ZERO).0 < 0.0, "{m:?}");
            for t in m.triangles() {
                let mid = (t[0] + t[1] + t[2]) / 3.0;
                for p in [t[0], t[1], t[2], mid] {
                    assert!(proxy.distance(p).0 > 0.0, "{m:?}: {p} внутри заменителя");
                }
            }
        }
    }

    #[test]
    fn triangle_counts() {
        let counts: Vec<usize> = kinds().iter().map(|m| m.triangles().len()).collect();
        assert_eq!(counts, vec![20, 320, 12, 12]);
    }
}
