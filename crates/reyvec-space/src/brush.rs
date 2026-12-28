//! Кисти мира (Кс.2, Кс.3, Кс.7, `docs/roadmap/posle-fabriki.md`): зона на уровне и
//! файл кисти `.rbrush` с правилами — что ставить вдоль стен, в углы, в центр и по полу,
//! с какими весами, плотностью и отступами, с каким износом и обгорелостью (Сс.2, Сс.3).
//! Движок заполняет зону по правилам и числу случайности: то же число — та же
//! расстановка. Ручка зоны `years` — «годы запустения» (Кс.7): износ растёт, мусора по
//! полу больше. След события (Кс.3) — та же кисть в круге `around` вокруг точки-якоря.
//!
//! Каждая поставленная вещь встаёт предметом сцены «<зона> · <номер>» в конец списка,
//! как растительность: номера предметов из файла не сдвигаются.

use reyvec_sdf::Shape3;
use reyvec_sdf::material_file::MaterialEntry;
use reyvec_sdf::recipe::rng::Rng;
use serde::Deserialize;

/// Расширение файла кисти.
pub const BRUSH_EXTENSION: &str = ".rbrush";

/// Файл кисти (по имени): за ним следит перечитывание сцены.
pub fn is_brush_file(name: &str) -> bool {
    name.to_lowercase().ends_with(BRUSH_EXTENSION)
}

/// Файл кисти.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BrushFile {
    pub format: String,
    pub version: u32,
    #[serde(default)]
    pub title: String,
    /// Материалы для форм кисти (у моделей свои): дописываются к сцене, если такого
    /// имени там ещё нет.
    #[serde(default)]
    pub materials: Vec<MaterialEntry>,
    pub rules: Vec<Rule>,
}

/// Где правило ставит вещи.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub enum Place {
    /// Вдоль каждой стороны зоны, лицом внутрь, через `step` м.
    Wall,
    /// В каждый угол зоны, лицом внутрь.
    Corner,
    /// Одна вещь в середине зоны.
    Center,
    /// По полу внутри зоны: `density` вещей на квадратный метр, не ближе `spacing`
    /// друг к другу и к остальным вещам зоны.
    Floor,
}

/// Правило кисти.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rule {
    pub place: Place,
    pub items: Vec<Item>,
    /// Шаг вдоль стены, м.
    #[serde(default = "default_step")]
    pub step: f32,
    /// Вещей на квадратный метр пола.
    #[serde(default = "default_density")]
    pub density: f32,
    /// Не ближе, м, к другим вещам зоны.
    #[serde(default = "default_spacing")]
    pub spacing: f32,
    /// Отступ от края зоны внутрь, м.
    #[serde(default = "default_inset")]
    pub inset: f32,
    /// Износ моделей (Сс.2) от и до.
    #[serde(default)]
    pub wear: [f32; 2],
    /// Обгорелость моделей (Сс.3) от и до.
    #[serde(default)]
    pub burnt: [f32; 2],
    /// Насколько «годы запустения» множат число вещей по полу: при `years: 30` и
    /// `grows: 1` — вдвое больше. Мусор растёт, мебель нет.
    #[serde(default)]
    pub grows: f32,
    /// Как повернуть: `true` — случайно вокруг вертикали (по полу всегда случайно).
    #[serde(default)]
    pub any_turn: bool,
}

fn default_step() -> f32 {
    1.5
}
fn default_density() -> f32 {
    0.3
}
fn default_spacing() -> f32 {
    0.6
}
fn default_inset() -> f32 {
    0.4
}

/// Вещь правила: форма (обычно ссылка на модель `Use`) и её вес в выборе.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Item {
    pub shape: Shape3,
    #[serde(default)]
    pub material: String,
    #[serde(default = "one")]
    pub weight: f32,
}

fn one() -> f32 {
    1.0
}

/// Круг следа события (Кс.3): точка-якорь и радиус, м.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Around {
    pub at: [f32; 2],
    pub radius: f32,
}

/// Зона в файле сцены: `zones: [(name: "склад", brush: "brushes/sklad.rbrush",
/// points: [(-4, -3), (4, -3), (4, 3), (-4, 3)], seed: 1, years: 0)]`. Точки — X и Z
/// по полу на высоте `y`; вместо точек можно `around: (at: (x, z), radius: r)`.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ZoneEntry {
    pub name: String,
    pub brush: String,
    #[serde(default)]
    pub points: Vec<[f32; 2]>,
    #[serde(default)]
    pub around: Option<Around>,
    #[serde(default)]
    pub y: f32,
    #[serde(default)]
    pub seed: u64,
    /// Годы запустения (Кс.7): 0 — новое, 30 — износ +0,75 и мусора вдвое.
    #[serde(default)]
    pub years: f32,
}

/// Поставленная вещь: форма, материал, место и поворот вокруг вертикали (градусы).
#[derive(Clone, Debug, PartialEq)]
pub struct Placed {
    pub shape: Shape3,
    pub material: String,
    pub at: [f32; 3],
    pub turn: f32,
}

/// Сколько вещей самое большее ставит одна зона.
pub const MAX_PLACED: usize = 2000;

impl ZoneEntry {
    /// Контур зоны против часовой стрелки (если смотреть сверху, по X и −Z не важно:
    /// нормали стен считаются по знаку площади).
    pub fn outline(&self) -> Result<Vec<[f32; 2]>, String> {
        if let Some(a) = self.around {
            if a.radius <= 0.0 {
                return Err("around: радиус больше нуля".into());
            }
            return Ok((0..16)
                .map(|k| {
                    let t = k as f32 / 16.0 * std::f32::consts::TAU;
                    [a.at[0] + a.radius * t.cos(), a.at[1] + a.radius * t.sin()]
                })
                .collect());
        }
        if self.points.len() < 3 {
            return Err("у зоны нужно хотя бы три точки (points) или круг (around)".into());
        }
        if area(&self.points).abs() < 1e-4 {
            return Err("точки зоны лежат на одной линии".into());
        }
        Ok(self.points.clone())
    }
}

/// Площадь многоугольника со знаком (плюс — против часовой в осях X, Z).
fn area(p: &[[f32; 2]]) -> f32 {
    let mut s = 0.0;
    for i in 0..p.len() {
        let (a, b) = (p[i], p[(i + 1) % p.len()]);
        s += a[0] * b[1] - b[0] * a[1];
    }
    s * 0.5
}

fn inside(p: &[[f32; 2]], x: f32, z: f32) -> bool {
    let mut odd = false;
    let mut j = p.len() - 1;
    for i in 0..p.len() {
        let (a, b) = (p[i], p[j]);
        if (a[1] > z) != (b[1] > z) && x < (b[0] - a[0]) * (z - a[1]) / (b[1] - a[1]) + a[0] {
            odd = !odd;
        }
        j = i;
    }
    odd
}

/// Расстояние от точки до ближайшей стороны.
fn edge_distance(p: &[[f32; 2]], x: f32, z: f32) -> f32 {
    let mut best = f32::MAX;
    for i in 0..p.len() {
        let (a, b) = (p[i], p[(i + 1) % p.len()]);
        let (dx, dz) = (b[0] - a[0], b[1] - a[1]);
        let len2 = (dx * dx + dz * dz).max(1e-12);
        let t = (((x - a[0]) * dx + (z - a[1]) * dz) / len2).clamp(0.0, 1.0);
        let (px, pz) = (a[0] + t * dx - x, a[1] + t * dz - z);
        best = best.min((px * px + pz * pz).sqrt());
    }
    best
}

/// Поворот вокруг вертикали (градусы), при котором лицо вещи (+Z) смотрит по `(nx, nz)`.
fn facing(nx: f32, nz: f32) -> f32 {
    nx.atan2(nz).to_degrees()
}

fn pick<'a>(items: &'a [Item], rng: &mut Rng) -> Option<&'a Item> {
    let total: f32 = items.iter().map(|i| i.weight.max(0.0)).sum();
    if total <= 0.0 {
        return None;
    }
    let mut r = rng.unit() * total;
    for i in items {
        r -= i.weight.max(0.0);
        if r <= 0.0 {
            return Some(i);
        }
    }
    items.last()
}

/// Износ и обгорелость модели: у ссылки `Use` — свои поля, у остальных форм — ничего.
fn weathered(item: &Item, rule: &Rule, years: f32, rng: &mut Rng) -> Shape3 {
    let mut shape = item.shape.clone();
    let wear =
        (rng.range(rule.wear[0], rule.wear[1].max(rule.wear[0])) + years / 40.0).clamp(0.0, 1.0);
    let burnt = rng
        .range(rule.burnt[0], rule.burnt[1].max(rule.burnt[0]))
        .clamp(0.0, 1.0);
    let seed = rng.next_u64() % 1000 + 1;
    if let Shape3::Use {
        wear: w,
        wear_seed,
        burnt: b,
        ..
    } = &mut shape
    {
        if wear > 0.0 {
            *w = wear;
            *wear_seed = seed;
        }
        if burnt > 0.0 {
            *b = burnt;
        }
    }
    shape
}

/// Расставляет вещи кисти `brush` в зоне `zone`.
pub fn place(brush: &BrushFile, zone: &ZoneEntry) -> Result<Vec<Placed>, String> {
    if brush.format != "reyvec-brush" {
        return Err(format!(
            "format: \"{}\", а нужен \"reyvec-brush\"",
            brush.format
        ));
    }
    let outline = zone.outline()?;
    let ccw = area(&outline) > 0.0;
    let rng = Rng::new(zone.seed);
    let mut out: Vec<Placed> = Vec::new();
    let years = zone.years.max(0.0);
    let free = |out: &[Placed], x: f32, z: f32, d: f32| {
        out.iter().all(|p| {
            let (dx, dz) = (p.at[0] - x, p.at[2] - z);
            dx * dx + dz * dz >= d * d
        })
    };
    for (ri, rule) in brush.rules.iter().enumerate() {
        if rule.items.is_empty() {
            return Err(format!("правило {}: нет вещей (items)", ri + 1));
        }
        let mut rng = rng.split(&format!("правило {ri}"));
        let put = |out: &mut Vec<Placed>, x: f32, z: f32, turn: f32, rng: &mut Rng| {
            if out.len() >= MAX_PLACED {
                return;
            }
            if let Some(item) = pick(&rule.items, rng) {
                let turn = if rule.any_turn {
                    rng.range(0.0, 360.0)
                } else {
                    turn
                };
                out.push(Placed {
                    shape: weathered(item, rule, years, rng),
                    material: item.material.clone(),
                    at: [x, zone.y, z],
                    turn,
                });
            }
        };
        match rule.place {
            Place::Wall => {
                let step = rule.step.max(0.1);
                for i in 0..outline.len() {
                    let (a, b) = (outline[i], outline[(i + 1) % outline.len()]);
                    let (dx, dz) = (b[0] - a[0], b[1] - a[1]);
                    let len = (dx * dx + dz * dz).sqrt();
                    if len < step {
                        continue;
                    }
                    // Внутрь — влево от стороны при обходе против часовой стрелки.
                    let (mut nx, mut nz) = (-dz / len, dx / len);
                    if !ccw {
                        (nx, nz) = (-nx, -nz);
                    }
                    let count = (len / step).floor() as usize;
                    let start = (len - (count as f32 - 1.0) * step) * 0.5;
                    for k in 0..count {
                        let t = (start + k as f32 * step) / len;
                        let x = a[0] + dx * t + nx * rule.inset;
                        let z = a[1] + dz * t + nz * rule.inset;
                        if free(&out, x, z, rule.spacing) {
                            put(&mut out, x, z, facing(nx, nz), &mut rng);
                        }
                    }
                }
            }
            Place::Corner => {
                let n = outline.len();
                for i in 0..n {
                    let (p, prev, next) =
                        (outline[i], outline[(i + n - 1) % n], outline[(i + 1) % n]);
                    let mut dx = (prev[0] - p[0]) + (next[0] - p[0]);
                    let mut dz = (prev[1] - p[1]) + (next[1] - p[1]);
                    let len = (dx * dx + dz * dz).sqrt().max(1e-6);
                    (dx, dz) = (dx / len, dz / len);
                    let (x, z) = (p[0] + dx * rule.inset * 1.4, p[1] + dz * rule.inset * 1.4);
                    // Выпуклый угол: биссектриса смотрит внутрь, иначе — наружу.
                    if inside(&outline, x, z) && free(&out, x, z, rule.spacing) {
                        put(&mut out, x, z, facing(dx, dz), &mut rng);
                    }
                }
            }
            Place::Center => {
                let n = outline.len() as f32;
                let x = outline.iter().map(|p| p[0]).sum::<f32>() / n;
                let z = outline.iter().map(|p| p[1]).sum::<f32>() / n;
                put(&mut out, x, z, 0.0, &mut rng);
            }
            Place::Floor => {
                let lo = outline
                    .iter()
                    .fold([f32::MAX; 2], |m, p| [m[0].min(p[0]), m[1].min(p[1])]);
                let hi = outline
                    .iter()
                    .fold([f32::MIN; 2], |m, p| [m[0].max(p[0]), m[1].max(p[1])]);
                let more = 1.0 + rule.grows * years / 30.0;
                let want = (area(&outline).abs() * rule.density.max(0.0) * more).round() as usize;
                let want = want.min(MAX_PLACED);
                let mut placed = 0;
                let mut tries = 0;
                while placed < want && tries < want * 30 + 30 {
                    tries += 1;
                    let x = rng.range(lo[0], hi[0]);
                    let z = rng.range(lo[1], hi[1]);
                    if !inside(&outline, x, z)
                        || edge_distance(&outline, x, z) < rule.inset
                        || !free(&out, x, z, rule.spacing)
                    {
                        continue;
                    }
                    let turn = rng.range(0.0, 360.0);
                    put(&mut out, x, z, turn, &mut rng);
                    placed += 1;
                }
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn brush(text: &str) -> BrushFile {
        ron::Options::default()
            .with_default_extension(ron::extensions::Extensions::IMPLICIT_SOME)
            .from_str(text)
            .unwrap()
    }

    fn room(years: f32) -> ZoneEntry {
        ZoneEntry {
            name: "склад".into(),
            brush: String::new(),
            points: vec![[-4.0, -3.0], [4.0, -3.0], [4.0, 3.0], [-4.0, 3.0]],
            around: None,
            y: 0.0,
            seed: 7,
            years,
        }
    }

    const STORE: &str = r#"(format: "reyvec-brush", version: 1, rules: [
        (place: Wall, step: 2.2, inset: 0.4, items: [(shape: Use(model: "склад/стеллаж"))]),
        (place: Corner, items: [(shape: Sphere(radius: 0.3), material: "м")]),
        (place: Floor, density: 0.1, spacing: 1.0, inset: 1.0, grows: 1.0,
            items: [(shape: Use(model: "кузница/ведро"), weight: 2), (shape: Use(model: "bench/бочка"))]),
    ])"#;

    #[test]
    fn walls_face_inside_corners_fill_and_the_floor_keeps_distance() {
        let b = brush(STORE);
        let placed = place(&b, &room(0.0)).unwrap();
        // Стены 8 и 6 м через 2,2: по 3 и по 2 стеллажа, дважды.
        let racks: Vec<_> = placed
            .iter()
            .filter(|p| matches!(&p.shape, Shape3::Use { model, .. } if model == "склад/стеллаж"))
            .collect();
        assert_eq!(racks.len(), 10, "{racks:?}");
        for r in &racks {
            // Лицо (+Z после поворота) смотрит к середине.
            let t = r.turn.to_radians();
            let (fx, fz) = (t.sin(), t.cos());
            assert!(fx * -r.at[0] + fz * -r.at[2] > 0.0, "{r:?}");
        }
        let corners = placed
            .iter()
            .filter(|p| matches!(p.shape, Shape3::Sphere { .. }))
            .count();
        assert_eq!(corners, 4);
        // По полу: внутри, не ближе метра к краю и друг к другу.
        let floor: Vec<_> = placed.iter().skip(14).collect();
        assert!(!floor.is_empty());
        for (i, a) in floor.iter().enumerate() {
            assert!(a.at[0].abs() <= 3.0 && a.at[2].abs() <= 2.0, "{a:?}");
            for b in &floor[i + 1..] {
                let d = ((a.at[0] - b.at[0]).powi(2) + (a.at[2] - b.at[2]).powi(2)).sqrt();
                assert!(d >= 1.0 - 1e-4);
            }
        }
        // То же число — та же расстановка.
        assert_eq!(placed, place(&b, &room(0.0)).unwrap());
    }

    #[test]
    fn years_wear_things_out_and_add_clutter() {
        let b = brush(STORE);
        let new = place(&b, &room(0.0)).unwrap();
        let old = place(&b, &room(30.0)).unwrap();
        assert!(old.len() > new.len(), "{} против {}", old.len(), new.len());
        let wear = |p: &Placed| match &p.shape {
            Shape3::Use { wear, .. } => *wear,
            _ => 0.0,
        };
        assert!(new.iter().all(|p| wear(p) == 0.0));
        assert!(
            old.iter()
                .filter(|p| matches!(p.shape, Shape3::Use { .. }))
                .all(|p| wear(p) >= 0.75)
        );
    }

    #[test]
    fn a_trace_fills_a_circle_around_its_anchor() {
        let b = brush(
            r#"(format: "reyvec-brush", version: 1, rules: [
                (place: Center, items: [(shape: Use(model: "мебель/шкаф", state: "открыт"))], burnt: (1.0, 1.0)),
                (place: Floor, density: 0.8, spacing: 0.5, inset: 0.2, items: [(shape: Use(model: "кузница/угли"))]),
            ])"#,
        );
        let zone = ZoneEntry {
            around: Some(Around {
                at: [5.0, 1.0],
                radius: 2.0,
            }),
            points: Vec::new(),
            ..room(0.0)
        };
        let placed = place(&b, &zone).unwrap();
        let first = &placed[0];
        assert!((first.at[0] - 5.0).abs() < 0.01 && (first.at[2] - 1.0).abs() < 0.01);
        assert!(matches!(first.shape, Shape3::Use { burnt, .. } if burnt == 1.0));
        assert!(placed.len() > 3);
        for p in &placed {
            let d = ((p.at[0] - 5.0).powi(2) + (p.at[2] - 1.0).powi(2)).sqrt();
            assert!(d <= 2.0, "{p:?}");
        }
    }

    #[test]
    fn bad_zones_say_what_is_wrong() {
        let b = brush(STORE);
        let mut z = room(0.0);
        z.points.truncate(2);
        assert!(place(&b, &z).unwrap_err().contains("три точки"));
        let mut bad = b.clone();
        bad.format = "x".into();
        assert!(
            place(&bad, &room(0.0))
                .unwrap_err()
                .contains("reyvec-brush")
        );
    }
}

/// Картинка зон (Кс.6): PNG, где каждый чистый цвет — своя кисть. Картинка ложится на пол
/// прямоугольником `size` (метры по X и Z) с серединой в `at`; верх картинки — дальний
/// край (−Z). Пиксели одного цвета собираются в прямоугольники, каждый — зона с этой кистью.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ZoneMapEntry {
    /// Путь к PNG от папки сцены.
    pub image: String,
    pub size: [f32; 2],
    #[serde(default)]
    pub at: [f32; 2],
    #[serde(default)]
    pub y: f32,
    #[serde(default)]
    pub seed: u64,
    #[serde(default)]
    pub years: f32,
    /// Цвет → кисть. Цвета, которых нет в списке (белый фон), пропускаются.
    pub colors: Vec<ZoneColor>,
}

/// Цвет картинки зон и его кисть.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ZoneColor {
    /// Цвет 0–255; совпадение с точностью ±24 по каждому каналу (сглаживание краёв Paint).
    pub color: [u8; 3],
    pub brush: String,
    #[serde(default)]
    pub name: String,
}

/// Сколько прямоугольников самое большее даёт картинка: мелкая пестрота — не карта.
pub const MAX_MAP_ZONES: usize = 256;

impl ZoneMapEntry {
    /// Зоны из картинки размера `w`×`h` с цветами `rgb` (по 3 байта на пиксель, строки сверху).
    pub fn zones_from_pixels(
        &self,
        w: usize,
        h: usize,
        rgb: &[u8],
    ) -> Result<Vec<ZoneEntry>, String> {
        if w == 0 || h == 0 || rgb.len() < w * h * 3 {
            return Err("картинка зон пустая".into());
        }
        if !(self.size[0] > 0.0 && self.size[1] > 0.0) {
            return Err("у картинки зон размер должен быть больше нуля".into());
        }
        let near = |p: usize, c: [u8; 3]| {
            (0..3).all(|k| (rgb[p * 3 + k] as i32 - c[k] as i32).abs() <= 24)
        };
        // Номер цвета каждого пикселя (или нет).
        let class: Vec<Option<usize>> = (0..w * h)
            .map(|p| self.colors.iter().position(|c| near(p, c.color)))
            .collect();
        let mut used = vec![false; w * h];
        let (cw, ch) = (self.size[0] / w as f32, self.size[1] / h as f32);
        let (x0, z0) = (
            self.at[0] - self.size[0] / 2.0,
            self.at[1] - self.size[1] / 2.0,
        );
        let mut out = Vec::new();
        for y in 0..h {
            for x in 0..w {
                let p = y * w + x;
                let Some(c) = class[p] else { continue };
                if used[p] {
                    continue;
                }
                // Жадно: вправо, пока тот же цвет, потом вниз, пока вся полоса того же цвета.
                let mut x1 = x + 1;
                while x1 < w && !used[y * w + x1] && class[y * w + x1] == Some(c) {
                    x1 += 1;
                }
                let mut y1 = y + 1;
                while y1 < h && (x..x1).all(|i| !used[y1 * w + i] && class[y1 * w + i] == Some(c)) {
                    y1 += 1;
                }
                for yy in y..y1 {
                    for xx in x..x1 {
                        used[yy * w + xx] = true;
                    }
                }
                if out.len() == MAX_MAP_ZONES {
                    return Err(format!(
                        "в картинке зон больше {MAX_MAP_ZONES} прямоугольников — нужна карта чистыми цветами крупными пятнами"
                    ));
                }
                let (ax, bx) = (x0 + x as f32 * cw, x0 + x1 as f32 * cw);
                let (az, bz) = (z0 + y as f32 * ch, z0 + y1 as f32 * ch);
                let col = &self.colors[c];
                let base = if col.name.is_empty() {
                    &col.brush
                } else {
                    &col.name
                };
                let k = out.len();
                out.push(ZoneEntry {
                    name: format!("{base} {}", k + 1),
                    brush: col.brush.clone(),
                    points: vec![[ax, az], [bx, az], [bx, bz], [ax, bz]],
                    around: None,
                    y: self.y,
                    seed: self.seed.wrapping_add(k as u64),
                    years: self.years,
                });
            }
        }
        Ok(out)
    }
}

#[cfg(test)]
mod map_tests {
    use super::*;

    fn map() -> ZoneMapEntry {
        ZoneMapEntry {
            image: String::new(),
            size: [4.0, 2.0],
            at: [0.0, 0.0],
            y: 0.0,
            seed: 1,
            years: 0.0,
            colors: vec![
                ZoneColor {
                    color: [255, 0, 0],
                    brush: "a.rbrush".into(),
                    name: "склад".into(),
                },
                ZoneColor {
                    color: [0, 0, 255],
                    brush: "b.rbrush".into(),
                    name: String::new(),
                },
            ],
        }
    }

    /// Кс.6: пятна чистых цветов становятся прямоугольными зонами своих кистей, белое
    /// пропускается, края картинки ложатся на края `size`.
    #[test]
    fn colour_patches_become_zones() {
        let (r, b, w) = ([250u8, 10, 5], [0u8, 0, 255], [255u8, 255, 255]);
        // 4×2: верхняя строка — две красные и две синие, нижняя — две красные и белые.
        let px = [r, r, b, b, r, r, w, w];
        let rgb: Vec<u8> = px.iter().flatten().copied().collect();
        let zones = map().zones_from_pixels(4, 2, &rgb).unwrap();
        assert_eq!(zones.len(), 2, "{zones:?}");
        assert_eq!(zones[0].brush, "a.rbrush");
        assert_eq!(zones[0].name, "склад 1");
        assert_eq!(
            zones[0].points,
            vec![[-2.0, -1.0], [0.0, -1.0], [0.0, 1.0], [-2.0, 1.0]]
        );
        assert_eq!(zones[1].brush, "b.rbrush");
        assert_eq!(
            zones[1].points,
            vec![[0.0, -1.0], [2.0, -1.0], [2.0, 0.0], [0.0, 0.0]]
        );
        assert!(zones.iter().all(|z| z.outline().is_ok()));
        assert_ne!(zones[0].seed, zones[1].seed);
    }

    #[test]
    fn a_noisy_picture_is_refused() {
        let mut rgb = Vec::new();
        for k in 0..(40 * 40) {
            let c = if (k + k / 40) % 2 == 0 {
                [255u8, 0, 0]
            } else {
                [255, 255, 255]
            };
            rgb.extend(c);
        }
        let e = map().zones_from_pixels(40, 40, &rgb).unwrap_err();
        assert!(e.contains("прямоугольников"), "{e}");
    }
}
