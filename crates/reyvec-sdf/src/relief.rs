//! Рельеф по карте высот (Кр.1, docs/roadmap/krasivaya-scena.md): ровная поверхность
//! выглядит выпуклой. Для точки поверхности освещение делает несколько шагов вдоль взгляда
//! «внутрь» карты высот и находит, какая точка рельефа видна на самом деле (parallax
//! occlusion mapping), потом несколько шагов от неё к солнцу — в тени ли она у соседнего
//! камня. Так делает мостовая из статьи Guillermo Siles «Flat cobbles» (2026): 6 шагов к
//! глазу и 4 к солнцу, размытая высота для тени, уточнение точки попадания. Сдвиг начала
//! шага в каждом кадре (накопление) мы не берём: шагов больше, и точка уточняется дважды.
//!
//! Здесь же генератор картинки рельефа: мостовая из камней (цвет и высота в одной
//! картинке RGBA, высота — в прозрачности). Всё, что считает шейдер
//! (`shaders/include/relief.slang`), сначала написано здесь и проверено тестами.

use crate::model3d::ModelTexture;
use glam::{Vec2, Vec3};
use serde::{Deserialize, Serialize};

/// Рельеф материала в файле сцены: `relief: (kind: Cobbles, size: 0.14, depth: 0.035)`.
/// Цвет камней — `color` материала, у каждого камня свой оттенок.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ReliefEntry {
    /// Что за рельеф. Пока один вид — мостовая.
    #[serde(default)]
    pub kind: ReliefKind,
    /// Размер одного камня, м.
    #[serde(default = "default_size")]
    pub size: f32,
    /// Глубина щелей между камнями (высота рельефа), м.
    #[serde(default = "default_depth")]
    pub depth: f32,
    /// Ширина щели — доля размера камня.
    #[serde(default = "default_gap")]
    pub gap: f32,
    /// Разброс цвета камней: 0 — все одного цвета.
    #[serde(default = "default_variation")]
    pub variation: f32,
    /// Цвет земли в щелях (`"#rrggbb"` или линейный).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gap_color: Option<crate::material_file::Color3>,
    /// Число случайности: другое число — другая раскладка камней.
    #[serde(default)]
    pub seed: u32,
}

/// Вид рельефа.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub enum ReliefKind {
    /// Мостовая: неровные скруглённые камни, между ними земля.
    #[default]
    Cobbles,
}

fn default_size() -> f32 {
    0.14
}
fn default_depth() -> f32 {
    0.035
}
fn default_gap() -> f32 {
    0.05
}
fn default_variation() -> f32 {
    0.25
}

/// Камней по стороне картинки: картинка повторяется, и у повтора свой узор только через
/// столько камней.
pub const STONES: u32 = 16;
/// Точек картинки по стороне (128 на камень).
pub const PIXELS: u32 = 2048;
/// Цвет земли в щелях по умолчанию (линейный).
pub const GAP_COLOR: [f32; 3] = [0.035, 0.03, 0.025];

/// Готовый рельеф материала: картинка и её размер в мире. В буфере сцены — слова 16–18
/// записи материала (номер картинки, сторона картинки в метрах, глубина в метрах).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ReliefMap {
    /// Номер картинки в списке текстур сцены плюс 1 (как `Material3::texture`).
    pub texture: u32,
    /// Сторона картинки в мире, м.
    pub tile: f32,
    /// Высота рельефа, м.
    pub depth: f32,
    /// Точек картинки по стороне.
    pub pixels: u32,
}

impl ReliefEntry {
    /// Сторона картинки в мире, м.
    pub fn tile(&self) -> f32 {
        self.size.max(0.01) * STONES as f32
    }

    /// Проверка чисел файла.
    pub fn check(&self) -> Result<(), String> {
        if !(self.size > 0.0 && self.size <= 10.0) {
            return Err(format!(
                "рельеф: размер камня {} м — нужно от 0 до 10",
                self.size
            ));
        }
        if !(self.depth >= 0.0 && self.depth <= self.size) {
            return Err(format!(
                "рельеф: глубина {} м — нужно от 0 до размера камня",
                self.depth
            ));
        }
        if !(0.0..=0.6).contains(&self.gap) {
            return Err(format!("рельеф: щель {} — нужно от 0 до 0,6", self.gap));
        }
        Ok(())
    }
}

// ---------------------------------------------------------------------------------
// Генератор мостовой.

/// Случайное число 0…1 для целой точки решётки `(x, y)` и потока `k`. Как `relief_hash`
/// не нужен шейдеру: картинка считается один раз на процессоре.
fn hash(x: i32, y: i32, k: u32, seed: u32) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x8da6_b343)
        ^ (y as u32).wrapping_mul(0xd816_3841)
        ^ k.wrapping_mul(0xcb1a_b31f)
        ^ seed.wrapping_mul(0x1656_67b1);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2c1b_3c6d);
    h ^= h >> 12;
    h = h.wrapping_mul(0x297a_2d39);
    h ^= h >> 15;
    (h >> 8) as f32 / (1u32 << 24) as f32
}

/// Плавный шум 0…1 с повтором через `period` клеток.
fn value_noise(p: Vec2, period: i32, k: u32, seed: u32) -> f32 {
    let i = p.floor();
    let f = p - i;
    let s = f * f * (Vec2::splat(3.0) - 2.0 * f);
    let (x, y) = (i.x as i32, i.y as i32);
    let at = |dx: i32, dy: i32| {
        hash(
            (x + dx).rem_euclid(period),
            (y + dy).rem_euclid(period),
            k,
            seed,
        )
    };
    let a = at(0, 0) + (at(1, 0) - at(0, 0)) * s.x;
    let b = at(0, 1) + (at(1, 1) - at(0, 1)) * s.x;
    a + (b - a) * s.y
}

/// Шум из нескольких октав (0…1), повтор через `period` клеток первой октавы.
fn fbm(p: Vec2, period: i32, k: u32, seed: u32) -> f32 {
    let (mut sum, mut amp, mut norm, mut scale) = (0.0, 0.5, 0.0, 1);
    for o in 0..4 {
        sum += amp * value_noise(p * scale as f32, period * scale, k + o, seed);
        norm += amp;
        amp *= 0.5;
        scale *= 2;
    }
    sum / norm
}

/// Точка камня в клетке `c` (повтор через [`STONES`]): середина клетки со сдвигом.
fn stone_point(c: (i32, i32), seed: u32) -> Vec2 {
    let n = STONES as i32;
    let (x, y) = (c.0.rem_euclid(n), c.1.rem_euclid(n));
    Vec2::new(
        0.5 + 0.7 * (hash(x, y, 1, seed) - 0.5),
        0.5 + 0.7 * (hash(x, y, 2, seed) - 0.5),
    )
}

/// Скругление углов камня, в клетках.
const ROUND: f32 = 0.07;

/// Ближайший камень к точке `p` (в клетках) и расстояние до его границы (тоже в клетках):
/// точный способ Иниго Килеса — сначала ближайшая точка, потом расстояние до серединных
/// перпендикуляров к соседним.
fn nearest_stone(p: Vec2, seed: u32) -> ((i32, i32), Vec2, f32) {
    let cell = p.floor();
    let f = p - cell;
    let (cx, cy) = (cell.x as i32, cell.y as i32);
    let mut best = (f32::MAX, (0, 0), Vec2::ZERO);
    for dy in -1..=1 {
        for dx in -1..=1 {
            let c = (cx + dx, cy + dy);
            let r = Vec2::new(dx as f32, dy as f32) + stone_point(c, seed) - f;
            let d = r.length_squared();
            if d < best.0 {
                best = (d, c, r);
            }
        }
    }
    let (_, c, mr) = best;
    // Мягкий минимум расстояний до серединных перпендикуляров: углы камня скруглены, а
    // не острые, как у многоугольника.
    let mut sum = 0.0f32;
    let mut hard = f32::MAX;
    for dy in -2..=2 {
        for dx in -2..=2 {
            let o = (c.0 + dx, c.1 + dy);
            if o == c {
                continue;
            }
            let r = Vec2::new((o.0 - cx) as f32, (o.1 - cy) as f32) + stone_point(o, seed) - f;
            let d = r - mr;
            if d.length_squared() > 1e-8 {
                let b = (0.5 * (mr + r)).dot(d.normalize());
                hard = hard.min(b);
                sum += (-b / ROUND).exp();
            }
        }
    }
    let border = if sum > 0.0 {
        (-ROUND * sum.ln()).max(hard - 4.0 * ROUND)
    } else {
        hard
    };
    (c, mr, border)
}

/// Высота (0…1) и линейный цвет мостовой в точке `p` (в клетках камней).
pub fn cobble_at(entry: &ReliefEntry, base: [f32; 3], gap_color: [f32; 3], p: Vec2) -> (f32, Vec3) {
    let seed = entry.seed;
    let n = STONES as i32;
    let (c, to_center, border) = nearest_stone(p, seed);
    let (cx, cy) = (c.0.rem_euclid(n), c.1.rem_euclid(n));
    let inside = border - entry.gap * 0.5;
    // Скругление края камня — четверть круга шириной 0,42 клетки; вершина у камней разная.
    let k = (inside / 0.42).clamp(0.0, 1.0);
    let profile = (1.0 - (1.0 - k) * (1.0 - k)).max(0.0).sqrt();
    let top = 0.82 + 0.18 * hash(cx, cy, 3, seed);
    // Камень немного наклонён: сторона, куда он «сел», ниже.
    let tilt = Vec2::new(hash(cx, cy, 4, seed) - 0.5, hash(cx, cy, 5, seed) - 0.5);
    let lean = 0.12 * tilt.dot(-to_center);
    let bumps = fbm(p * 4.0, 4 * n, 10, seed) - 0.5;
    let floor = 0.06 + 0.08 * fbm(p * 3.0, 3 * n, 20, seed);
    let stone_h = top * profile + lean * profile + 0.05 * bumps * profile;
    let h = floor.max(stone_h).clamp(0.0, 1.0);

    // Цвет камня: свой оттенок и яркость, мелкие пятна, край темнее, вытертая вершина
    // светлее. Щель — земля с пятнами.
    let b = Vec3::from(base);
    let v = entry.variation;
    let shade = 1.0 + v * (hash(cx, cy, 6, seed) * 2.0 - 1.0);
    let hue = Vec3::new(
        1.0 + 0.5 * v * (hash(cx, cy, 7, seed) - 0.5),
        1.0,
        1.0 + 0.5 * v * (hash(cx, cy, 8, seed) - 0.5),
    );
    let spots = 0.75 + 0.5 * fbm(p * 6.0, 6 * n, 30, seed);
    let worn = profile.powi(6) * 0.25;
    let stone = b * hue * shade * spots * (0.65 + 0.35 * profile) * (1.0 + worn);
    let dirt = Vec3::from(gap_color) * (0.7 + 0.6 * fbm(p * 5.0, 5 * n, 40, seed));
    let cover = ((stone_h - floor) / 0.08).clamp(0.0, 1.0);
    let color = dirt.lerp(stone, cover);
    (h, color.clamp(Vec3::ZERO, Vec3::ONE))
}

fn to_srgb_byte(c: f32) -> u8 {
    let c = c.clamp(0.0, 1.0);
    let s = if c <= 0.003_130_8 {
        c * 12.92
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    };
    (s * 255.0 + 0.5) as u8
}

/// Картинка рельефа `pixels`×`pixels` с уровнями уменьшения: цвет (sRGB) и высота в
/// прозрачности. `base` — линейный цвет материала. Картинка повторяется без шва.
pub fn cobbles_texture(entry: &ReliefEntry, base: [f32; 3], pixels: u32) -> ModelTexture {
    let gap = entry
        .gap_color
        .as_ref()
        .and_then(|c| c.linear().ok())
        .unwrap_or(GAP_COLOR);
    let scale = STONES as f32 / pixels as f32;
    let mut level = vec![0u8; (pixels * pixels * 4) as usize];
    // Полосами по потокам: картинка 2048² — четыре миллиона точек.
    let threads = std::thread::available_parallelism()
        .map_or(1, |n| n.get())
        .min(16);
    let rows = (pixels as usize).div_ceil(threads);
    std::thread::scope(|scope| {
        for (band, chunk) in level.chunks_mut(rows * pixels as usize * 4).enumerate() {
            scope.spawn(move || {
                for (i, px) in chunk.chunks_exact_mut(4).enumerate() {
                    let i = i as u32 + (band * rows) as u32 * pixels;
                    let (x, y) = (i % pixels, i / pixels);
                    let p = Vec2::new(x as f32 + 0.5, y as f32 + 0.5) * scale;
                    let (h, c) = cobble_at(entry, base, gap, p);
                    px[0] = to_srgb_byte(c.x);
                    px[1] = to_srgb_byte(c.y);
                    px[2] = to_srgb_byte(c.z);
                    px[3] = (h * 255.0 + 0.5) as u8;
                }
            });
        }
    });
    let mut levels = vec![level];
    let mut w = pixels;
    while w > 1 {
        let next = crate::model3d::halve(levels.last().expect("есть уровень"), w, w, false);
        w /= 2;
        levels.push(next);
    }
    ModelTexture {
        // Своё место в списке номеров картинок: не совпадает с картинками файлов моделей.
        image: usize::MAX / 2 + entry.seed as usize,
        width: pixels,
        height: pixels,
        levels,
        linear: false,
        coverage: None,
    }
}

// ---------------------------------------------------------------------------------
// Шаги по рельефу — как в shaders/include/relief.slang, строка в строку.

/// Высота картинки 0…1 в точке `uv` (сторона картинки — 1, с повтором) на уровне `lod`:
/// смешивание четырёх точек, как у сэмплера видеокарты (без смешивания уровней).
pub fn sample_height(t: &ModelTexture, uv: Vec2, lod: u32) -> f32 {
    let lod = (lod as usize).min(t.levels.len() - 1);
    let w = (t.width >> lod).max(1) as i32;
    let level = &t.levels[lod];
    let p = uv * w as f32 - Vec2::splat(0.5);
    let i = p.floor();
    let f = p - i;
    let at = |x: i32, y: i32| {
        let (x, y) = (x.rem_euclid(w), y.rem_euclid(w));
        f32::from(level[((y * w + x) * 4 + 3) as usize]) / 255.0
    };
    let (x, y) = (i.x as i32, i.y as i32);
    let a = at(x, y) + (at(x + 1, y) - at(x, y)) * f.x;
    let b = at(x, y + 1) + (at(x + 1, y + 1) - at(x, y + 1)) * f.x;
    a + (b - a) * f.y
}

/// Оси поверхности для рельефа с нормалью `n`: две оси вдоль поверхности. Картинка лежит
/// по мировым осям, самым близким к поверхности (у пола — X и Z, у стены — её две),
/// поэтому соседние плиты пола продолжают узор без шва. Как `relief_axes`.
pub fn relief_axes(n: Vec3) -> (Vec3, Vec3) {
    let a = n.abs();
    let t0 = if a.y >= a.x && a.y >= a.z {
        Vec3::X
    } else if a.x >= a.z {
        Vec3::Z
    } else {
        Vec3::X
    };
    let t = (t0 - n * n.dot(t0)).normalize();
    let b = n.cross(t);
    (t, b)
}

/// Где взгляд встретил рельеф: точка картинки и глубина под поверхностью (0…1 от
/// высоты рельефа).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ReliefHit {
    pub uv: Vec2,
    pub depth: f32,
}

/// Шаги вдоль взгляда внутрь рельефа. `v` — направление к глазу в осях поверхности
/// (z — по нормали, больше нуля), `scale` — высота рельефа в долях стороны картинки
/// (глубина / сторона). Шагов больше, когда смотрят вскользь. Найдя камень, точка
/// уточняется дважды по линии между последними шагами (у статьи — одно уточнение и
/// сдвиг начала по кадрам). Как `relief_march`.
pub fn relief_march(height: &dyn Fn(Vec2) -> f32, uv: Vec2, v: Vec3, scale: f32) -> ReliefHit {
    let vz = v.z.max(0.12);
    let steps = relief_steps(vz);
    let delta = -Vec2::new(v.x, v.y) / vz * scale;
    let step = 1.0 / steps as f32;
    let mut prev = (0.0, 1.0 - height(uv));
    if prev.1 <= 0.0 {
        return ReliefHit { uv, depth: 0.0 };
    }
    for i in 1..=steps {
        let d = i as f32 * step;
        let gap = 1.0 - height(uv + delta * d) - d;
        if gap <= 0.0 {
            let (mut a, mut b) = (prev, (d, gap));
            for _ in 0..2 {
                let w = a.1 / (a.1 - b.1);
                let dm = a.0 + (b.0 - a.0) * w;
                let gm = 1.0 - height(uv + delta * dm) - dm;
                if gm > 0.0 {
                    a = (dm, gm);
                } else {
                    b = (dm, gm);
                }
            }
            let w = a.1 / (a.1 - b.1);
            let depth = a.0 + (b.0 - a.0) * w;
            return ReliefHit {
                uv: uv + delta * depth,
                depth,
            };
        }
        prev = (d, gap);
    }
    ReliefHit {
        uv: uv + delta,
        depth: 1.0,
    }
}

/// Шагов к глазу при наклоне взгляда `vz` (косинус угла к нормали): 12 сверху, 40
/// вскользь. Как `relief_steps`.
pub fn relief_steps(vz: f32) -> u32 {
    (40.0 + (12.0 - 40.0) * vz.clamp(0.0, 1.0)).round() as u32
}

/// Шагов к солнцу.
pub const SHADOW_STEPS: u32 = 8;

/// Доля солнца (1 — светло, 0 — тень соседнего камня) в точке `hit`: шаги от неё вверх
/// к солнцу `l` (в осях поверхности) по размытой высоте `blurred` — у резкой тени были
/// бы чёрные рваные линии (как в статье). Мягкость — по тому, насколько камень выше луча.
/// Как `relief_shadow`.
pub fn relief_shadow(blurred: &dyn Fn(Vec2) -> f32, hit: ReliefHit, l: Vec3, scale: f32) -> f32 {
    if l.z <= 0.0 {
        return 0.0;
    }
    if hit.depth <= 0.0 {
        return 1.0;
    }
    let delta = Vec2::new(l.x, l.y) / l.z.max(0.05) * scale;
    let mut lit: f32 = 1.0;
    for i in 1..=SHADOW_STEPS {
        let rise = hit.depth * i as f32 / SHADOW_STEPS as f32;
        let d = hit.depth - rise;
        let surface = 1.0 - blurred(hit.uv + delta * rise);
        let block = d - surface - 0.03;
        lit = lit.min((1.0 - block * 6.0).clamp(0.0, 1.0));
    }
    lit
}

/// Нормаль рельефа в осях поверхности по высоте в точке `uv`: разности соседних точек
/// через `texel` (доля стороны). `scale` — как у [`relief_march`]. Как `relief_normal`.
pub fn relief_normal(height: &dyn Fn(Vec2) -> f32, uv: Vec2, texel: f32, scale: f32) -> Vec3 {
    let dx = height(uv + Vec2::new(texel, 0.0)) - height(uv - Vec2::new(texel, 0.0));
    let dy = height(uv + Vec2::new(0.0, texel)) - height(uv - Vec2::new(0.0, texel));
    let k = scale / (2.0 * texel);
    Vec3::new(-dx * k, -dy * k, 1.0).normalize()
}

/// Свет неба в щели: чем ниже точка, тем меньше неба она видит. Как `relief_sky`.
pub fn relief_sky(height: f32) -> f32 {
    0.35 + 0.65 * (height / 0.6).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry() -> ReliefEntry {
        ReliefEntry {
            kind: ReliefKind::Cobbles,
            size: default_size(),
            depth: default_depth(),
            gap: default_gap(),
            variation: default_variation(),
            gap_color: None,
            seed: 0,
        }
    }

    #[test]
    fn картинка_повторяется_без_шва() {
        let e = entry();
        let n = STONES as f32;
        for k in 0..50 {
            let p = Vec2::new(k as f32 * 0.173 % n, k as f32 * 0.311 % n);
            let a = cobble_at(&e, [0.3; 3], GAP_COLOR, p);
            let b = cobble_at(&e, [0.3; 3], GAP_COLOR, p + Vec2::new(n, 0.0));
            let c = cobble_at(&e, [0.3; 3], GAP_COLOR, p + Vec2::new(0.0, -n));
            assert!((a.0 - b.0).abs() < 1e-4 && (a.0 - c.0).abs() < 1e-4, "{p}");
            assert!((a.1 - b.1).length() < 1e-4, "{p}");
        }
    }

    #[test]
    fn у_камня_вершина_выше_щели() {
        let e = entry();
        let mut stone = 0;
        let mut gap = 0;
        for y in 0..128 {
            for x in 0..128 {
                let p = Vec2::new(x as f32, y as f32) * (STONES as f32 / 128.0);
                let (_, _, border) = nearest_stone(p, e.seed);
                let (h, _) = cobble_at(&e, [0.3; 3], GAP_COLOR, p);
                if border < e.gap * 0.5 {
                    assert!(h < 0.2, "щель {p}: {h}");
                    gap += 1;
                } else if border > 0.25 {
                    assert!(h > 0.6, "камень {p}: {h}");
                    stone += 1;
                }
            }
        }
        assert!(stone > 800 && gap > 300, "{stone} {gap}");
    }

    /// Высота из формулы: плоская ступенька — слева (u < 0,5) камень высотой 1, справа
    /// щель высотой 0.
    fn step(uv: Vec2) -> f32 {
        if uv.x.rem_euclid(1.0) < 0.5 { 1.0 } else { 0.0 }
    }

    #[test]
    fn сверху_точка_не_сдвигается() {
        let hit = relief_march(&step, Vec2::new(0.25, 0.5), Vec3::Z, 0.1);
        assert_eq!(hit.uv, Vec2::new(0.25, 0.5));
        assert_eq!(hit.depth, 0.0);
    }

    #[test]
    fn вскользь_взгляд_упирается_в_стенку_камня() {
        // Глаз слева-сверху (v.x < 0), точка — в щели у стенки: взгляд идёт вправо вниз
        // и упирается... нет — глаз справа: v.x > 0, шаги идут влево к стенке камня u=0,5.
        let v = Vec3::new(0.8, 0.0, 0.6).normalize();
        let hit = relief_march(&step, Vec2::new(0.52, 0.5), v, 0.1);
        assert!((hit.uv.x - 0.5).abs() < 0.01, "{hit:?}");
        assert!(hit.depth > 0.1 && hit.depth < 0.3, "{hit:?}");
        // Дальше от стенки — взгляд доходит до дна щели.
        let hit = relief_march(&step, Vec2::new(0.9, 0.5), v, 0.1);
        assert!((hit.depth - 1.0).abs() < 1e-3, "{hit:?}");
    }

    #[test]
    fn в_щели_у_камня_тень_от_солнца_за_камнем() {
        let hit = ReliefHit {
            uv: Vec2::new(0.55, 0.5),
            depth: 1.0,
        };
        let sun_over_stone = Vec3::new(-0.6, 0.0, 0.8);
        let sun_other_side = Vec3::new(0.6, 0.0, 0.8);
        assert_eq!(relief_shadow(&step, hit, sun_over_stone, 0.1), 0.0);
        assert_eq!(relief_shadow(&step, hit, sun_other_side, 0.1), 1.0);
        let top = ReliefHit {
            uv: Vec2::new(0.25, 0.5),
            depth: 0.0,
        };
        assert_eq!(relief_shadow(&step, top, sun_over_stone, 0.1), 1.0);
    }

    #[test]
    fn нормаль_смотрит_от_камня() {
        let ramp = |uv: Vec2| uv.x;
        let n = relief_normal(&ramp, Vec2::new(0.5, 0.5), 0.01, 0.1);
        assert!(n.x < 0.0 && n.y.abs() < 1e-5 && n.z > 0.9, "{n}");
    }

    #[test]
    fn оси_лежат_на_поверхности() {
        for n in [
            Vec3::Y,
            Vec3::X,
            -Vec3::Z,
            Vec3::new(0.3, 0.9, 0.1).normalize(),
        ] {
            let (t, b) = relief_axes(n);
            assert!(t.dot(n).abs() < 1e-5 && b.dot(n).abs() < 1e-5 && t.dot(b).abs() < 1e-5);
            assert!((t.cross(b) - n).length() < 1e-4, "{n}");
        }
    }

    /// Снимок мостовой процессором для подбора вида: `RELIEF_PREVIEW=путь.png cargo test
    /// -p reyvec-sdf relief_preview -- --ignored`. Камера на высоте 1,6 м, солнце как в
    /// сцене «3D» (SUN).
    #[test]
    #[ignore]
    fn relief_preview() {
        let Ok(path) = std::env::var("RELIEF_PREVIEW") else {
            return;
        };
        let mut e = entry();
        if let Ok(s) = std::env::var("RELIEF_SEED") {
            e.seed = s.parse().unwrap();
        }
        let base = [0.2, 0.18, 0.155];
        let t = cobbles_texture(&e, base, PIXELS);
        let tile = e.tile();
        let scale = e.depth / tile;
        let sun = Vec3::new(0.4969, 0.7950, 0.3478);
        let (w, h) = (960u32, 540u32);
        let eye = Vec3::new(
            0.0,
            std::env::var("RELIEF_EYE").map_or(1.6, |v| v.parse().unwrap()),
            0.0,
        );
        let pitch: f32 = -0.45;
        let fwd = Vec3::new(0.0, pitch.sin(), -pitch.cos());
        let right = fwd.cross(Vec3::Y).normalize();
        let up = right.cross(fwd);
        let focal = 1.0 / (0.5f32 * 1.0).tan();
        let color_at = |uv: Vec2, lod: u32| {
            let lod = (lod as usize).min(t.levels.len() - 1);
            let n = (t.width >> lod).max(1) as i32;
            let q = uv * n as f32;
            let (x, y) = (
                (q.x.floor() as i32).rem_euclid(n),
                (q.y.floor() as i32).rem_euclid(n),
            );
            let px = &t.levels[lod][((y * n + x) * 4) as usize..][..3];
            Vec3::new(px[0] as f32, px[1] as f32, px[2] as f32) / 255.0
        };
        let mut img = image::RgbImage::new(w, h);
        let (ta, tb) = relief_axes(Vec3::Y);
        for y in 0..h {
            for x in 0..w {
                let sx = (x as f32 + 0.5) / w as f32 * 2.0 - 1.0;
                let sy = 1.0 - (y as f32 + 0.5) / h as f32 * 2.0;
                let dir = (fwd * focal + right * sx * (w as f32 / h as f32) + up * sy).normalize();
                let sky =
                    Vec3::new(0.45, 0.55, 0.7).lerp(Vec3::new(0.2, 0.3, 0.55), dir.y.max(0.0));
                let c = if dir.y >= -1e-4 {
                    sky
                } else {
                    let d = -eye.y / dir.y;
                    let p = eye + dir * d;
                    let uv = Vec2::new(p.dot(ta), p.dot(tb)) / tile;
                    let meters = d * 2.0 / (focal * h as f32) / (-dir.y).max(0.05).sqrt();
                    let texels = meters / tile * PIXELS as f32;
                    let lod = texels.max(1.0).log2().floor() as u32;
                    let hgt = |q: Vec2| sample_height(&t, q, lod);
                    let blur = |q: Vec2| sample_height(&t, q, lod + 2);
                    let v = -dir;
                    let vt = Vec3::new(v.dot(ta), v.dot(tb), v.y);
                    let hit = relief_march(&hgt, uv, vt, scale);
                    let texel = (1u32 << lod) as f32 / PIXELS as f32;
                    let nt = relief_normal(&hgt, hit.uv, texel, scale);
                    let n = ta * nt.x + tb * nt.y + Vec3::Y * nt.z;
                    let lt = Vec3::new(sun.dot(ta), sun.dot(tb), sun.y);
                    let shadow = relief_shadow(&blur, hit, lt, scale);
                    let albedo = color_at(hit.uv, lod);
                    let albedo = albedo.powf(2.2);
                    let light = Vec3::new(1.0, 0.95, 0.85) * 2.2 * n.dot(sun).max(0.0) * shadow
                        + Vec3::new(0.25, 0.30, 0.40) * relief_sky(hgt(hit.uv));
                    let col = albedo * light;
                    let haze = 1.0 - (-(d / 60.0).powi(2)).exp();
                    col.lerp(sky, haze)
                };
                let c = c.powf(1.0 / 2.2);
                img.put_pixel(
                    x,
                    y,
                    image::Rgb([c.x, c.y, c.z].map(|v| (v.clamp(0.0, 1.0) * 255.0) as u8)),
                );
            }
        }
        img.save(path).unwrap();
    }

    #[test]
    fn картинка_с_уровнями() {
        let t = cobbles_texture(&entry(), [0.3; 3], 64);
        assert_eq!(t.levels.len(), 7);
        assert_eq!(t.levels[6].len(), 4);
        let h = sample_height(&t, Vec2::new(0.3, 0.7), 0);
        assert!((0.0..=1.0).contains(&h));
    }
}
