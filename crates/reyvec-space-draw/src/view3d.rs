//! «Мир в конусе зрения» (этап 7.6к): в кадр идут только объекты, которые хоть как-то
//! влияют на картинку. Остальные не попадают в буфер сцены и в сетку отсева — для
//! видеокарты их в этом кадре нет.
//!
//! Объект влияет на кадр, если:
//!
//! - его шар-граница хоть краем в пирамиде камеры (с запасом [`AO_MARGIN`]: затенение в
//!   углах пробует поле до полуметра от видимой поверхности и различает расстояния до
//!   [`AO_REACH`]);
//! - или он может бросить тень на видимое: луч тени от видимой точки к солнцу или к одной
//!   из ламп с тенью проходит через него или рядом (мягкая полутень). Для этого
//!   проверяется «тень» объекта — капсула от него в сторону от света, толще на ширину
//!   полутени, — и если она задевает пирамиду камеры, объект остаётся.
//!
//! - или его видно в отражении: в кадре есть блестящая поверхность (материал с блеском),
//!   и объект достаёт до неё лучом отражения ([`Mirrors`]). У плоского зеркала-пола это
//!   точная проверка (объект, отражённый в плоскости, попадает в пирамиду камеры), у
//!   остальных — «не дальше длины луча отражения от блестящего предмета».
//!
//! Бесконечные объекты (пол) остаются всегда. Проверка только оставляет лишнее, но не
//! выбрасывает нужное: тест `culling_keeps_the_picture` сравнивает лучи глаза и тени по
//! полной и урезанной сцене и требует полного совпадения.

use glam::{Mat4, Vec3, Vec4};

use crate::frame::SpaceFrame;
use reyvec_sdf::shape3d::{Lamp3, Material3, SHADOW_LAMPS, Shape3};

/// Направление на солнце — как SUN в `include/space.slang`.
pub const SUN: Vec3 = Vec3::new(0.4969, 0.7950, 0.3478);
/// Дальше этого луч тени к солнцу не идёт (как в `raymarch_shadow.slang`).
pub const SUN_FAR: f32 = 30.0;
/// Жёсткость края тени от солнца и от ламп (как в `raymarch_shadow.slang`): полутень у
/// точки на расстоянии t вдоль луча тени шириной до t / k.
pub const SUN_HARDNESS: f32 = 12.0;
pub const LAMP_HARDNESS: f32 = 10.0;
/// Дальше этого затенение в углах расстояние не различает (`AO_REACH` в
/// `raymarch_shadow.slang`).
pub const AO_REACH: f32 = 1.0;
/// Запас вокруг пирамиды: пробы затенения в углах уходят от видимой точки до 0,4 м
/// (вдоль нормали и наклонно от неё, плюс подъём точки над поверхностью), и объект
/// дальше [`AO_REACH`] от любой пробы на них не влияет.
pub const AO_MARGIN: f32 = 2.0;

/// Пирамида камеры: шесть плоскостей, внутри — `dot(n, p) + d >= 0`.
#[derive(Clone, Copy, Debug)]
pub struct Frustum {
    planes: [Vec4; 6],
}

impl Frustum {
    /// Пирамида из матрицы «мир → экран» (Vulkan: глубина 0…1, обратная или прямая —
    /// неважно). Способ Грибба и Хартманна: плоскости — суммы и разности строк матрицы.
    pub fn new(view_proj: Mat4) -> Self {
        let r = |i: usize| view_proj.row(i);
        let raw = [
            r(3) + r(0),
            r(3) - r(0),
            r(3) + r(1),
            r(3) - r(1),
            r(2),
            r(3) - r(2),
        ];
        Self {
            planes: raw.map(|p| p / p.truncate().length().max(1e-12)),
        }
    }

    /// Задевает ли шар пирамиду (с запасом). Может сказать «да» лишний раз у углов
    /// пирамиды, но «нет» — только если шар точно снаружи.
    pub fn sphere(&self, c: Vec3, r: f32) -> bool {
        self.planes.iter().all(|p| p.truncate().dot(c) + p.w >= -r)
    }

    /// Задевает ли капсула (отрезок `a`–`b` толщиной `r`) пирамиду: снаружи, только если
    /// оба конца за одной плоскостью дальше `r`.
    pub fn capsule(&self, a: Vec3, b: Vec3, r: f32) -> bool {
        self.planes.iter().all(|p| {
            let n = p.truncate();
            (n.dot(a) + p.w).max(n.dot(b) + p.w) >= -r
        })
    }
}

/// Дальше этого луч отражения не идёт (`REFLECT_FAR` в `raymarch_reflect.slang`).
pub const REFLECT_FAR: f32 = 80.0;

/// Есть ли в форме блестящий материал (в нём что-то отражается).
fn shiny(shape: &Shape3, outer: Option<u32>, materials: &[Material3]) -> bool {
    match shape {
        Shape3::Paint { material, shape } => shiny(shape, Some(*material), materials),
        Shape3::Union { shapes, .. } | Shape3::Intersect { shapes, .. } => {
            shapes.iter().any(|s| shiny(s, outer, materials))
        }
        Shape3::Subtract { base, cut, .. } => {
            shiny(base, outer, materials) || cut.iter().any(|s| shiny(s, outer, materials))
        }
        Shape3::Move { shape, .. }
        | Shape3::Animate { shape, .. }
        | Shape3::Mirror { shape, .. }
        | Shape3::Repeat { shape, .. } => shiny(shape, outer, materials),
        Shape3::Stack { edits } => edits.iter().any(|e| shiny(&e.shape, outer, materials)),
        _ => materials
            .get(outer.unwrap_or(0) as usize)
            .is_some_and(|m| m.shine > 0.0),
    }
}

/// Блестящие поверхности в кадре: что в них может отразиться, отсеивать нельзя.
#[derive(Default)]
struct Mirrors {
    /// Видимые блестящие предметы: шар-граница, раздутый на длину луча отражения и
    /// длину тени (отражённая точка тоже затенена).
    reach: Vec<(Vec3, f32)>,
    /// Блестящие плоскости (пол): нормаль и сдвиг, `dot(n, p) + d = 0`.
    planes: Vec<(Vec3, f32)>,
    /// Блестит бесконечная форма сложнее плоскости: отразиться может что угодно.
    all: bool,
}

impl Mirrors {
    fn new(frame: &SpaceFrame, frustum: &Frustum, materials: &[Material3]) -> Self {
        let mut out = Self::default();
        if !materials.iter().any(|m| m.shine > 0.0) {
            return out;
        }
        for s in &frame.shapes {
            if !shiny(s, None, materials) {
                continue;
            }
            match s.bounds() {
                Some((c, r)) => {
                    if frustum.sphere(c, r) {
                        out.reach.push((c, r + REFLECT_FAR + SUN_FAR));
                    }
                }
                None => match reyvec_sdf::shape3d::compile(s).ok().and_then(|p| p.plane()) {
                    Some(plane) => out.planes.push(plane),
                    None => out.all = true,
                },
            }
        }
        // Модели из треугольников: блестящая часть — зеркало по своим вершинам.
        for m in &frame.meshes {
            if !materials
                .get(m.material as usize)
                .is_some_and(|m| m.shine > 0.0)
            {
                continue;
            }
            let mut lo = Vec3::splat(f32::INFINITY);
            let mut hi = Vec3::splat(f32::NEG_INFINITY);
            for p in m.triangles.iter().flatten() {
                lo = lo.min(*p);
                hi = hi.max(*p);
            }
            if lo.x <= hi.x {
                let (c, r) = ((lo + hi) * 0.5, (hi - lo).length() * 0.5);
                if frustum.sphere(c, r) {
                    out.reach.push((c, r + REFLECT_FAR + SUN_FAR));
                }
            }
        }
        // Модели на видеокарте (С.9е): шары частей посчитаны при загрузке.
        for m in &frame.models {
            for (k, p) in m.parts.iter().enumerate() {
                if !materials
                    .get(p.material as usize)
                    .is_some_and(|m| m.shine > 0.0)
                {
                    continue;
                }
                if let Some((c, r)) = m.part_sphere(k)
                    && frustum.sphere(c, r)
                {
                    out.reach.push((c, r + REFLECT_FAR + SUN_FAR));
                }
            }
        }
        out
    }

    /// Может ли объект с шаром (c, r) или его тень попасть в отражение.
    fn shows(&self, frustum: &Frustum, sun: Option<Vec3>, c: Vec3, r: f32) -> bool {
        self.all
            || self
                .reach
                .iter()
                .any(|&(m, reach)| c.distance_squared(m) <= (reach + r) * (reach + r))
            || self.planes.iter().any(|&(n, d)| {
                // Плоское зеркало показывает мир, отражённый в плоскости: объект виден,
                // если его отражение в пирамиде камеры. Тень от солнца — та же капсула,
                // что у прямого взгляда, тоже отражённая.
                let flip = |p: Vec3| p - 2.0 * (n.dot(p) + d) * n;
                frustum.sphere(flip(c), r + AO_MARGIN)
                    || sun.is_some_and(|sun| {
                        frustum.capsule(
                            flip(c),
                            flip(c - sun * SUN_FAR),
                            r + SUN_FAR / SUN_HARDNESS,
                        )
                    })
            })
    }
}

/// Что известно о сцене кадра для проверки теней.
struct Shadows<'a> {
    lamps: &'a [Lamp3],
    /// Направление на солнце, если оно есть. У 2.5D-уровня его нет (SCENE_NO_SUN), и
    /// заслонки солнца не нужны.
    sun: Option<Vec3>,
    /// Ниже этой высоты видимых точек нет (весь мир над полом), или `None`.
    floor: Option<f32>,
}

impl Shadows<'_> {
    /// Может ли объект с шаром (c, r) бросить тень или полутень на точку пирамиды.
    fn casts(&self, frustum: &Frustum, c: Vec3, r: f32) -> bool {
        // Солнце: луч от видимой точки p идёт к солнцу, объект на нём — p = c − SUN·t.
        // Над самым нижним видимым местом луч поднимается, поэтому тень не длиннее
        // подъёма от пола до верха объекта.
        let sun = self.sun.is_some_and(|sun| {
            let length = self.floor.map_or(SUN_FAR, |y| {
                ((c.y + r - y) / sun.y.max(0.05)).clamp(0.0, SUN_FAR)
            });
            frustum.capsule(c, c - sun * length, r + length / SUN_HARDNESS)
        });
        sun || self.lamps.iter().take(SHADOW_LAMPS).any(|l| {
            let at = Vec3::from(l.at);
            let d = c.distance(at);
            if d <= r + 1e-3 {
                return frustum.sphere(at, l.range);
            }
            // Точки, которым объект закрывает лампу, лежат в конусе от лампы через
            // объект, не дальше дальности лампы. Конус берём капсулой по его самой
            // широкой части плюс полутень.
            let beyond = (l.range - (d - r)).max(0.0);
            let dir = (c - at) / d;
            let spread = (d + beyond) * r / (d * d - r * r).max(1e-6).sqrt();
            frustum.capsule(c, c + dir * beyond, spread.max(r) + beyond / LAMP_HARDNESS)
        })
    }
}

/// Сколько объектов было и сколько осталось в кадре.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ViewCullStats {
    pub total: usize,
    pub kept: usize,
}

/// Убирает из кадра объекты, не влияющие на картинку камеры `view_proj`. `sun` —
/// направление на солнце, если оно есть: без него (2.5D-уровень, SCENE_NO_SUN) объект остаётся только ради взгляда и
/// ламп. Раньше уровень отсеивался как сцена с солнцем, а в нём есть стена, и
/// [`lowest_visible`] не знал нижней границы: каждый объект проверялся как заслонка
/// солнца конусом в 30 м, и в кадр комнаты попадали десятки объектов коридора.
///
/// `materials` — материалы сцены: по блеску находятся зеркала, в которых видно то, что
/// за спиной камеры (пустой список — отражений нет).
pub fn cull_frame(
    frame: &mut SpaceFrame,
    view_proj: Mat4,
    sun: Option<Vec3>,
    materials: &[Material3],
) -> ViewCullStats {
    let frustum = Frustum::new(view_proj);
    let mirrors = Mirrors::new(frame, &frustum, materials);
    let floor = if sun.is_some() {
        lowest_visible(frame)
    } else {
        None
    };
    let shadows = Shadows {
        lamps: &frame.lamps,
        sun,
        floor,
    };
    let total = frame.shapes.len() + frame.proxies.len() + frame.glows.len();
    let keep = |s: &Shape3| match s.bounds() {
        None => true,
        Some((c, r)) => {
            frustum.sphere(c, r + AO_MARGIN)
                || shadows.casts(&frustum, c, r)
                || mirrors.shows(&frustum, sun, c, r)
        }
    };
    let shapes: Vec<bool> = frame.shapes.iter().map(keep).collect();
    // Заменители моделей невидимы: им важны только тени и углы.
    let proxies: Vec<bool> = frame.proxies.iter().map(keep).collect();
    // Флаги неподвижности (8.8б) — вместе с формами.
    if frame.still.len() == shapes.len() + proxies.len() {
        let mut kept = shapes.iter().chain(&proxies);
        frame.still.retain(|_| *kept.next().unwrap_or(&false));
    } else {
        frame.still.clear();
    }
    let mut kept = shapes.iter();
    frame.shapes.retain(|_| *kept.next().unwrap_or(&false));
    let mut kept = proxies.iter();
    frame.proxies.retain(|_| *kept.next().unwrap_or(&false));
    // Теней светящиеся не дают: нужны, только если их видно.
    frame.glows.retain(|s| {
        s.bounds()
            .is_none_or(|(c, r)| frustum.sphere(c, r) || mirrors.shows(&frustum, None, c, r))
    });
    ViewCullStats {
        total,
        kept: frame.shapes.len() + frame.proxies.len() + frame.glows.len(),
    }
}

/// Ниже какой высоты в кадре нет видимых точек: если все бесконечные формы —
/// горизонтальные полы, это самый нижний из полов и шаров-границ. Иначе (стена, наклонная
/// плоскость, бесконечная форма сложнее плоскости) — неизвестно.
fn lowest_visible(frame: &SpaceFrame) -> Option<f32> {
    let mut low = f32::INFINITY;
    for s in frame.shapes.iter().chain(&frame.proxies) {
        match s.bounds() {
            Some((c, r)) => low = low.min(c.y - r),
            None => {
                let program = reyvec_sdf::shape3d::compile(s).ok()?;
                let (n, d) = program.plane()?;
                if n.y < 0.9999 {
                    return None;
                }
                // n ≈ (0, 1, 0): пол на высоте −d.
                low = low.min(-d / n.y);
            }
        }
    }
    low.is_finite().then_some(low)
}

#[cfg(test)]
mod tests {
    use super::*;
    use reyvec_sdf::Camera3D;

    #[test]
    fn frustum_sees_what_the_camera_sees() {
        let cam = Camera3D::looking_at(Vec3::new(0.0, 1.0, 5.0), Vec3::new(0.0, 1.0, 0.0));
        let f = Frustum::new(cam.view_proj(16.0 / 9.0));
        assert!(f.sphere(Vec3::new(0.0, 1.0, 0.0), 0.1));
        assert!(!f.sphere(Vec3::new(0.0, 1.0, 10.0), 1.0), "за спиной");
        assert!(!f.sphere(Vec3::new(40.0, 1.0, 0.0), 1.0), "сбоку");
        assert!(
            f.sphere(Vec3::new(0.0, 1.0, 6.0), 1.5),
            "за спиной, но задевает"
        );
        assert!(f.capsule(Vec3::new(0.0, 1.0, 10.0), Vec3::new(0.0, 1.0, -2.0), 0.1));
        // Плоская камера — то же.
        let mut flat = cam;
        flat.toggle_projection(5.0);
        let f = Frustum::new(flat.view_proj(16.0 / 9.0));
        assert!(f.sphere(Vec3::new(0.0, 1.0, 0.0), 0.1));
        assert!(!f.sphere(Vec3::new(40.0, 1.0, 0.0), 1.0));
    }

    /// Находка Романа 2026-11-26: у зеркала вплотную из отражения пропадали предметы за
    /// спиной камеры. Предмет за спиной остаётся, пока в кадре есть блестящее: зеркало
    /// (в пределах луча отражения) или блестящий пол (отражение предмета в кадре).
    #[test]
    fn things_behind_the_camera_stay_for_mirrors() {
        let cam = Camera3D::looking_at(Vec3::new(0.0, 1.0, 1.0), Vec3::new(0.0, 1.0, -3.0));
        let view_proj = cam.view_proj(16.0 / 9.0);
        let material = |shine: f32| Material3 {
            color: [0.5; 3],
            glow: 0.0,
            grid: false,
            texture: 0,
            shine,
            rough: 0.0,
            bulb: false,
            solid: None,
            maps: Default::default(),
        };
        let (dull, glossy) = (material(0.0), material(0.9));
        let behind = Vec3::new(0.5, 1.0, 6.0);
        let frame = |mirror: u32, floor: u32| SpaceFrame {
            shapes: vec![
                Shape3::Plane {
                    normal: [0.0, 1.0, 0.0],
                    offset: 0.0,
                }
                .paint(floor),
                Shape3::Box {
                    size: [4.0, 2.0, 0.1],
                    round: 0.0,
                }
                .at([0.0, 1.0, -3.0])
                .paint(mirror),
                Shape3::Sphere { radius: 0.3 }.at(behind.to_array()),
                // Далеко за спиной и высоко: ни в зеркале стены (дальше луча), ни в полу.
                Shape3::Sphere { radius: 0.3 }.at([0.0, 400.0, 300.0]),
            ],
            lamps: Vec::new(),
            meshes: Vec::new(),
            models: Vec::new(),
            proxies: Vec::new(),
            proxy_on_gpu: Vec::new(),
            glows: Vec::new(),
            still: Vec::new(),
            terrain: None,
            flow: None,
        };
        let materials = [dull, glossy];
        let kept = |mirror, floor, materials: &[Material3]| {
            let mut f = frame(mirror, floor);
            cull_frame(&mut f, view_proj, None, materials).kept
        };
        assert_eq!(kept(0, 0, &materials), 2, "без блеска шар за спиной лишний");
        assert_eq!(kept(1, 0, &materials), 3, "зеркало на стене его показывает");
        assert_eq!(kept(1, 0, &[]), 2, "отражения выключены");
        // Блестящий пол: отражение шара под полом камера, глядящая вперёд, не видит…
        assert_eq!(kept(0, 1, &materials), 2);
        // …а шар впереди над кадром, чьё отражение в полу в кадре, остаётся.
        let mut f = frame(0, 1);
        f.shapes[2] = Shape3::Sphere { radius: 0.3 }.at([0.0, 6.0, -3.0]);
        let mut plain = frame(0, 0);
        plain.shapes[2] = f.shapes[2].clone();
        let down = Camera3D::looking_at(Vec3::new(0.0, 1.0, 1.0), Vec3::new(0.0, 0.0, -1.0));
        let vp = down.view_proj(16.0 / 9.0);
        assert_eq!(cull_frame(&mut plain, vp, None, &materials).kept, 2);
        assert_eq!(cull_frame(&mut f, vp, None, &materials).kept, 3);
    }

    /// Без солнца (2.5D-уровень) объект, который держался в кадре только как заслонка
    /// солнца, отсеивается; видимый остаётся.
    #[test]
    fn no_sun_drops_sun_only_casters() {
        let cam = Camera3D::looking_at(Vec3::new(0.0, 1.0, 5.0), Vec3::new(0.0, 1.0, 0.0));
        let view_proj = cam.view_proj(16.0 / 9.0);
        let frame = || SpaceFrame {
            shapes: vec![
                // Стена: с ней нижняя граница видимого неизвестна, и тень солнца
                // считается во всю длину — как в уровне.
                Shape3::Plane {
                    normal: [0.0, 0.0, 1.0],
                    offset: 3.0,
                },
                Shape3::Sphere { radius: 0.3 }.at([0.0, 1.0, 0.0]),
                // Шар за спиной камеры, на луче от видимой точки к солнцу.
                Shape3::Sphere { radius: 0.5 }
                    .at((Vec3::new(0.0, 1.0, 0.0) + SUN * 15.0).to_array()),
            ],
            lamps: Vec::new(),
            meshes: Vec::new(),
            models: Vec::new(),
            proxies: Vec::new(),
            proxy_on_gpu: Vec::new(),
            glows: Vec::new(),
            still: Vec::new(),
            terrain: None,
            flow: None,
        };
        let mut with_sun = frame();
        assert_eq!(
            cull_frame(&mut with_sun, view_proj, Some(SUN), &[]).kept,
            3,
            "с солнцем заслонка нужна"
        );
        let mut no_sun = frame();
        assert_eq!(
            cull_frame(&mut no_sun, view_proj, None, &[]).kept,
            2,
            "без солнца она лишняя"
        );
        assert!(
            no_sun
                .shapes
                .iter()
                .any(|s| s.bounds().is_some_and(|(_, r)| (r - 0.3).abs() < 1e-6)),
            "видимый шар остался"
        );
    }
}
