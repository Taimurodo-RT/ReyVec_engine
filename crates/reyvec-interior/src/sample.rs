//! Цвет точки окна из снимков — на процессоре, строка в строку как `interior.slang`
//! (`crates/reyvec-gpu/shaders/interior.slang`). Это эталон: шейдер собирается только
//! в CI, а здесь всё проверяется тестами против прямого луча по комнате.
//!
//! Точка стекла `u` — доли окна (0…1 вправо и вниз, середина `c = (½, ½)`), луч `dir`
//! — в метрах комнаты (x вправо, y вверх, z вглубь, z > 0).

use glam::{Vec2, Vec3};

use crate::bake::{BoxAtlas, Views, srgb_value};
use crate::{BISECT_STEPS, KX, KY, MARCH_STEPS, f16_value};

/// Где окно на передней стене комнаты: левый нижний угол и размер, м. У витрины окно —
/// вся стена (`min = 0`, `size` — ширина и высота комнаты).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pane {
    pub min: Vec2,
    pub size: Vec2,
}

impl Pane {
    /// Окно на всю переднюю стену комнаты `room`.
    pub fn whole(room: Vec3) -> Pane {
        Pane {
            min: Vec2::ZERO,
            size: room.truncate(),
        }
    }
}

/// Двулинейное чтение цвета из клетки картинки (как `SampleLevel` с линейным
/// фильтром): `q` — доли клетки, точки за краем клетки не читаются (край прижат на
/// полточки внутрь). Картинка sRGB: фильтр идёт по линейным значениям.
pub fn bilinear(
    rgba: &[u8],
    width: u32,
    (cell_at, cell_size): ([u32; 2], [u32; 2]),
    q: Vec2,
) -> Vec3 {
    let size = Vec2::new(cell_size[0] as f32, cell_size[1] as f32);
    let p = (q * size).clamp(Vec2::splat(0.5), size - 0.5) - 0.5;
    let base = p.floor();
    let f = p - base;
    let x0 = base.x as u32;
    let y0 = base.y as u32;
    let x1 = (x0 + 1).min(cell_size[0] - 1);
    let y1 = (y0 + 1).min(cell_size[1] - 1);
    let texel = |x: u32, y: u32| {
        let i = (((cell_at[1] + y) * width + cell_at[0] + x) * 4) as usize;
        Vec3::new(
            srgb_value(rgba[i]),
            srgb_value(rgba[i + 1]),
            srgb_value(rgba[i + 2]),
        )
    };
    let top = texel(x0, y0).lerp(texel(x1, y0), f.x);
    let bottom = texel(x0, y1).lerp(texel(x1, y1), f.x);
    top.lerp(bottom, f.y)
}

/// Место точки окна `u` (доли окна) на стекле в метрах комнаты.
pub fn pane_point(pane: Pane, u: Vec2) -> Vec3 {
    Vec3::new(
        pane.min.x + u.x * pane.size.x,
        pane.min.y + (1.0 - u.y) * pane.size.y,
        0.0,
    )
}

/// «Комната-коробка»: луч из точки стекла `u` упирается в стену коробки `room`, точка
/// стены переводится в снимок комнаты (глаз посередине передней стены на расстоянии
/// глубины): `q = c + (P − c) / (1 + z / D)` в долях передней стены. `photo(q)` читает
/// снимок.
pub fn box_color(room: Vec3, pane: Pane, u: Vec2, dir: Vec3, photo: impl Fn(Vec2) -> Vec3) -> Vec3 {
    let from = pane_point(pane, u);
    // Выход из коробки: ближняя из дальних граней по осям.
    let mut t = f32::INFINITY;
    for axis in 0..3 {
        let d = dir[axis];
        if d.abs() > 1e-12 {
            let bound = if d > 0.0 { room[axis] } else { 0.0 };
            t = t.min((bound - from[axis]) / d);
        }
    }
    let p = from + dir * t.max(0.0);
    // Доли передней стены (вправо и вниз) и доля глубины.
    let b = Vec2::new(p.x / room.x, 1.0 - p.y / room.y);
    let depth = (p.z / room.z).max(0.0);
    let q = Vec2::splat(0.5) + (b - Vec2::splat(0.5)) / (1.0 + depth);
    photo(q)
}

/// «Коробка» по картинке снимков: клетка `cell` атласа `atlas`.
pub fn box_color_atlas(
    atlas: &BoxAtlas,
    cell: u32,
    room: Vec3,
    pane: Pane,
    u: Vec2,
    dir: Vec3,
) -> Vec3 {
    let at = [
        cell % atlas.columns * atlas.cell[0],
        cell / atlas.columns * atlas.cell[1],
    ];
    box_color(room, pane, u, dir, |q| {
        bilinear(&atlas.rgba, atlas.width(), (at, atlas.cell), q)
    })
}

/// Где и с каким весом брать снимок `a` между точками съёмки `grid`: номер левой точки
/// и доля до правой (прижата к 0…1 за краями).
pub fn bracket(grid: &[f32; 5], a: f32) -> (usize, f32) {
    let mut i = 0;
    while i < 3 && a > grid[i + 1] {
        i += 1;
    }
    let f = ((a - grid[i]) / (grid[i + 1] - grid[i])).clamp(0.0, 1.0);
    (i, f)
}

/// Чтение снимков витрины.
pub struct ViewTaps<'a> {
    pub views: &'a Views,
}

impl ViewTaps<'_> {
    /// Глубина ближней точки снимка `k` (номер 0…24) в доле окна `q`; 0 — за краем.
    pub fn depth(&self, k: usize, q: Vec2) -> f32 {
        if q.x < 0.0 || q.y < 0.0 || q.x >= 1.0 || q.y >= 1.0 {
            return 0.0;
        }
        let [w, h] = self.views.view;
        let x = ((q.x * w as f32) as u32).min(w - 1) + (k as u32 % 5) * w;
        let y = ((q.y * h as f32) as u32).min(h - 1) + (k as u32 / 5) * h;
        f16_value(self.views.depth[(y * 5 * w + x) as usize])
    }

    /// Самое большое расхождение глубин четырёх точек вокруг `q` (двулинейный отбор
    /// цвета) с `z`.
    pub fn depth_spread(&self, k: usize, q: Vec2, z: f32) -> f32 {
        let [w, h] = self.views.view;
        let p = q * Vec2::new(w as f32, h as f32) - 0.5;
        let mut worst = 0.0f32;
        for (dx, dy) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)] {
            let t = (p.floor() + Vec2::new(dx, dy) + 0.5) / Vec2::new(w as f32, h as f32);
            let d = self.depth(k, t.clamp(Vec2::ZERO, Vec2::splat(0.9999)));
            worst = worst.max((d - z).abs());
        }
        worst
    }

    /// Цвет снимка `k` в доле окна `q` (двулинейно).
    pub fn color(&self, k: usize, q: Vec2) -> Vec3 {
        let [w, h] = self.views.view;
        let at = [(k as u32 % 5) * w, (k as u32 / 5) * h];
        bilinear(&self.views.rgba, 5 * w, (at, [w, h]), q)
    }
}

/// Как прошёл поиск по снимкам (для тестов и счётчиков).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ViewHit {
    pub color: Vec3,
    /// Найденная глубина первой поверхности, м.
    pub z: f32,
    /// Ни один из четырёх ближних снимков не подошёл: взят лучший из всех 25.
    pub fallback: bool,
}

/// «25 снимков с глубиной» (плакат «Shopfront parallax»): точка окна `u` и луч `dir`
/// в метрах комнаты.
pub fn views_color(views: &Views, u: Vec2, dir: Vec3) -> ViewHit {
    let taps = ViewTaps { views };
    let room = views.size;
    let pane = views.pane;
    let [w, h] = pane.size.to_array();
    let e = views.eye;
    let c = Vec2::splat(0.5);
    // Наклон луча: сколько долей окна вправо и вниз на метр вглубь.
    let r = Vec2::new(dir.x / dir.z / w, -dir.y / dir.z / h);
    // Сдвиг точки съёмки, чей луч через u идёт как этот.
    let a = e * r - (u - c);
    // Выход из комнаты по глубине: задняя стена или боковые стены, пол и потолок (в
    // метрах: окно бывает меньше стены).
    let from = pane_point(pane, u);
    let slope = [dir.x / dir.z, dir.y / dir.z];
    let mut exit = room.z;
    for i in 0..2 {
        if slope[i] > 1e-9 {
            exit = exit.min((room[i] - from[i]) / slope[i]);
        } else if slope[i] < -1e-9 {
            exit = exit.min(-from[i] / slope[i]);
        }
    }
    let exit = exit.max(1e-3);
    let (ix, fx) = bracket(&KX, a.x);
    let (iy, fy) = bracket(&KY, a.y);
    let picks = [
        (
            iy * 5 + ix,
            Vec2::new(KX[ix], KY[iy]),
            (1.0 - fx) * (1.0 - fy),
        ),
        (
            iy * 5 + ix + 1,
            Vec2::new(KX[ix + 1], KY[iy]),
            fx * (1.0 - fy),
        ),
        (
            iy * 5 + ix + 5,
            Vec2::new(KX[ix], KY[iy + 1]),
            (1.0 - fx) * fy,
        ),
        (iy * 5 + ix + 6, Vec2::new(KX[ix + 1], KY[iy + 1]), fx * fy),
    ];
    let q_at = |k: Vec2, z: f32| u + (a - k) * (z / (e + z));
    // Запас пустоты: насколько дальше z видит самый дальнозоркий снимок. Уходящий снимок
    // гаснет на последних 5 % своей клетки — без скачков.
    let gap = |z: f32| {
        let mut far = 0.0f32;
        for &(n, k, b) in &picks {
            if b > 0.0 {
                far = far.max(taps.depth(n, q_at(k, z)) * (b / 0.05).min(1.0));
            }
        }
        far - z
    };
    let step = exit / MARCH_STEPS as f32;
    let mut lo = 0.0;
    let mut hi = exit;
    let mut found = false;
    for i in 1..=MARCH_STEPS {
        let z = step * i as f32;
        if gap(z) <= 0.0 {
            hi = z;
            found = true;
            break;
        }
        lo = z;
    }
    if found {
        for _ in 0..BISECT_STEPS {
            let mid = 0.5 * (lo + hi);
            if gap(mid) > 0.0 {
                lo = mid;
            } else {
                hi = mid;
            }
        }
    }
    let z = if found { 0.5 * (lo + hi) } else { exit };
    let mut sum = Vec3::ZERO;
    let mut total = 0.0;
    for &(n, k, b) in &picks {
        if b <= 0.0 {
            continue;
        }
        let q = q_at(k, z);
        let dk = taps.depth(n, q);
        if dk <= 0.0 {
            continue;
        }
        let e = 25.0 * (dk - z);
        let mut wk = b / (1.0 + e * e);
        if taps.depth_spread(n, q, z) > 0.09 {
            wk *= 0.25;
        }
        sum += taps.color(n, q) * wk;
        total += wk;
    }
    if total > 1e-4 {
        return ViewHit {
            color: sum / total,
            z,
            fallback: false,
        };
    }
    // Ни один из четырёх не видит эту точку: лучший из всех 25 по глубине и углу.
    let mut best = (f32::INFINITY, 0usize, Vec2::ZERO);
    for n in 0..25 {
        let k = Vec2::new(KX[n % 5], KY[n / 5]);
        let dk = taps.depth(n, q_at(k, z));
        if dk > 0.0 {
            let score = (dk - z).abs() + 0.02 * (a - k).length();
            if score < best.0 {
                best = (score, n, k);
            }
        }
    }
    ViewHit {
        color: taps.color(best.1, q_at(best.2, z)),
        z,
        fallback: true,
    }
}
