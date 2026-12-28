//! «Сплошные» материалы (решение 0028): цвет считается по точке внутри предмета, а не
//! по картинке на коже. Разрежешь доску — на срезе годовые кольца; обугленный кирпич
//! чернеет, мокрый бетон темнеет. Сами материалы — из библиотеки Matsynth
//! (`third_party/matsynth`, лицензия MPL-2.0), это один **источник** таких материалов
//! ([`SolidSource`]). Сцена называет материал по имени (`matter: "pine"`), а не
//! библиотеку, поэтому источник можно сменить, не трогая сцены.
//!
//! Видеокарта считает то же самое шейдером `include/matsynth/solid.slang` (перенос с
//! WGSL строка в строку, сверка с Rust — `third_party/matsynth/port/check.sh`). Здесь —
//! процессорный эталон того, как точка мира становится точкой «куска»
//! ([`piece_point`]) и что видно в ней ([`look_world`]), и запись для буфера сцены
//! ([`solid_words`]).
//!
//! Кусок — коробка в осях **детали** (Мт.2, `on: Part`, по умолчанию): примитива формы,
//! который дал материал в точке ([`crate::shape3d::Program::part_at`]). Предмет
//! двигается и крутится — рисунок вместе с ним; у каждой детали свой рисунок (её номер
//! смешан со случайным числом). Размер куска — размер детали, волокно вдоль оси `along`
//! детали. `on: World` — кусок в мире: середина `center`, размер `size` по осям мира.

use std::sync::atomic::{AtomicBool, Ordering};

use matsynth::earth::{Earth, Here};
use matsynth::solid::{At, Face, Matter, look};
use serde::{Deserialize, Serialize};

use crate::material_file::Color3;

/// Откуда материал. Новый источник добавляется вариантом и веткой в
/// `include/solid_material.slang` (слово 10 записи, биты 12–15), сцены не меняются.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub enum SolidSource {
    /// Matsynth: 27 строительных материалов (дерево, кирпич, бетон, металлы, ткани…).
    #[default]
    Matsynth,
    /// Почвы Matsynth (Мт.5): земля со слоями — дёрн, тёмный верхний слой, светлее ниже,
    /// внизу порода. Слой — по глубине под нетронутой поверхностью земли сцены: в
    /// воронке, траншее, стенке пещеры видно, что под травой. Имена — [`earth_names`].
    /// Всегда в мире (`on`, `along`, `center`, `size` не нужны).
    Earth,
}

/// Чем сделана видимая грань.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub enum SolidFace {
    /// Как с завода: строгано, покрашено, покрыто лаком.
    #[default]
    Finished,
    /// Распилено: ровно, со следами пилы, без покрытия.
    Sawn,
    /// Сломано: рвано, свежо, без покрытия.
    Broken,
}

/// Вдоль какой оси мира идёт волокно доски, ряд кирпича, прокат листа. Лицевая
/// сторона куска смотрит вверх (+Y), у `Y` (столб) — вдоль +Z.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub enum SolidAlong {
    #[default]
    X,
    Y,
    Z,
}

/// В чьих осях лежит кусок материала.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub enum SolidOn {
    /// В осях детали формы (Мт.2): рисунок двигается с предметом, у каждой детали свой.
    #[default]
    Part,
    /// В мире: `center` и `size` — середина и размер в мире.
    World,
}

/// Сплошной материал в файле сцены: поле `solid` у материала.
///
/// ```ron
/// (name: "доска", color: "#9a6a3a", solid: (matter: "pine", burn: 0.3)),
/// ```
///
/// `color` материала остаётся: так материал выглядит, когда сплошные материалы
/// выключены на панели (запасной простой вид).
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SolidEntry {
    /// Имя материала источника: `pine`, `oak`, `brick`, `concrete`, `mill_steel`… Все
    /// имена — [`matter_names`].
    pub matter: String,
    #[serde(default)]
    pub source: SolidSource,
    #[serde(default)]
    pub face: SolidFace,
    /// Чем стала грань выреза (Мт.3): там, где поверхность дала вырезающая часть
    /// (вычитание) или ограничивающая (пересечение). По умолчанию — распилено.
    #[serde(default = "sawn")]
    pub cut: SolidFace,
    /// Огонь: 0 — нет, 0,3 — подпалено, 1 — обуглено насквозь.
    #[serde(default)]
    pub burn: f32,
    /// Вода: 0 — сухо, 1 — насквозь мокро.
    #[serde(default)]
    pub wet: f32,
    /// Износ: 0 — новое, 1 — истёртое (краска, лак, половицы).
    #[serde(default)]
    pub wear: f32,
    /// Краска, глазурь или глина (для материалов, у которых она есть). Без неё — цвет
    /// источника по умолчанию.
    #[serde(default)]
    pub tint: Option<Color3>,
    /// Вдоль какой оси детали (у `on: World` — мира) идёт волокно.
    #[serde(default)]
    pub along: SolidAlong,
    /// В осях детали (по умолчанию) или мира.
    #[serde(default)]
    pub on: SolidOn,
    /// Середина куска (м): у `on: Part` — сдвиг от середины детали в её осях, у
    /// `on: World` — точка мира.
    #[serde(default)]
    pub center: [f32; 3],
    /// Размер куска (м) по осям детали (мира). Без него у `on: Part` — размер самой
    /// детали, у `on: World` — кусок огромный: нет краёв, у дерева кольца почти прямые.
    #[serde(default)]
    pub size: Option<[f32; 3]>,
    /// Случайное число куска: два куска с разными числами не совпадают рисунком.
    #[serde(default = "one")]
    pub seed: u32,
    /// Только у почв (`source: Earth`): живой покров сверху — 0 голая земля, 1 сплошь
    /// трава (мох, дёрн — какой у почвы). В раскопе покрова нет.
    #[serde(default)]
    pub cover: f32,
}

fn one() -> u32 {
    1
}

fn sawn() -> SolidFace {
    SolidFace::Sawn
}

/// Полуразмер куска без `size` (м).
const ENDLESS: f32 = 50.0;

/// Сплошной материал, готовый для буфера сцены.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Solid3 {
    pub source: SolidSource,
    /// Номер материала источника (у Matsynth — `Matter::id`).
    pub matter: u32,
    pub face: SolidFace,
    /// Грань выреза (Мт.3).
    pub cut: SolidFace,
    pub along: SolidAlong,
    pub on: SolidOn,
    pub center: [f32; 3],
    /// Полуразмер куска в его собственных осях (вдоль, поперёк, сквозь); нули у
    /// `on: Part` — размер детали.
    pub half: [f32; 3],
    /// Линейный цвет краски или глины.
    pub tint: [f32; 3],
    pub burn: f32,
    pub wet: f32,
    pub wear: f32,
    pub seed: u32,
    /// Пятна на куске (Мт.8): первые `stain_count` из `stains`, точки — в осях куска
    /// детали (как точка, которую видит [`look_part`], до перевода «вдоль волокна»).
    #[serde(default)]
    pub stains: [Stain3; MAX_STAINS],
    #[serde(default)]
    pub stain_count: u32,
    /// Живой покров почвы (Мт.5, только `source: Earth`).
    #[serde(default)]
    pub cover: f32,
}

/// Сколько пятен помнит один кусок (одна деталь предмета).
pub const MAX_STAINS: usize = 8;

/// Чем пятно (Мт.8).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub enum StainKind {
    /// Кровь: тёмно-красная, впиталась и блестит, пока мокрая.
    #[default]
    Blood,
    /// Грязь: бурая, матовая.
    Dirt,
    /// Сажа: место подпалено огнём (как `burn`, только пятном).
    Soot,
    /// Вода: место мокрое (как `wet`, только пятном).
    Water,
    /// Подпалина кольцом: сажа вокруг, середина (до половины радиуса) чистая — край дырки
    /// от пули (Мт.9).
    Scorch,
}

impl StainKind {
    fn id(self) -> u32 {
        match self {
            Self::Blood => 0,
            Self::Dirt => 1,
            Self::Soot => 2,
            Self::Water => 3,
            Self::Scorch => 4,
        }
    }
}

/// Пятно в файле сцены: поле `stains` у предмета.
///
/// ```ron
/// stains: [(at: (0.2, 0.1, 0.0), size: 0.15, kind: Blood)],
/// ```
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct StainEntry {
    /// Середина пятна (м): сдвиг от места предмета, в его осях (до `turn` и движения).
    /// Пятно ложится на ту деталь, что даёт поверхность ближе всего к этой точке.
    pub at: [f32; 3],
    /// Поперечник пятна (м).
    pub size: f32,
    #[serde(default)]
    pub kind: StainKind,
    /// Насколько густо: 0 — нет, 1 — во всю силу.
    #[serde(default = "full")]
    pub amount: f32,
    /// Случайное число: у двух пятен с разными числами разный край.
    #[serde(default = "one")]
    pub seed: u32,
}

fn full() -> f32 {
    1.0
}

/// Пятно, готовое для буфера сцены: середина в осях куска детали.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Stain3 {
    pub center: [f32; 3],
    pub radius: f32,
    pub kind: StainKind,
    pub amount: f32,
    pub seed: u32,
}

/// Что пятна делают с куском в точке: множитель цвета, мокрость, копоть и прибавка
/// шероховатости. Как `solid_stains` в `include/solid_material.slang`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StainMix {
    pub color: [f32; 3],
    pub wet: f32,
    pub burn: f32,
    pub rough: f32,
}

impl StainMix {
    pub const NONE: Self = Self {
        color: [1.0; 3],
        wet: 0.0,
        burn: 0.0,
        rough: 0.0,
    };
}

/// Целочисленный шум для края пятна. Как `stain_hash` в шейдере.
fn stain_hash(x: i32, y: i32, z: i32, seed: u32) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x8da6_b343)
        ^ (y as u32).wrapping_mul(0xd816_3841)
        ^ (z as u32).wrapping_mul(0xcb1a_b31f)
        ^ seed.wrapping_mul(0x1656_67b1);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2c1b_3c6d);
    h ^= h >> 12;
    h = h.wrapping_mul(0x297a_2d39);
    h ^= h >> 15;
    (h >> 8) as f32 / 16_777_216.0
}

/// Плавный шум 0…1 в точке `q` (решётка с шагом 1). Как `stain_noise` в шейдере.
fn stain_noise(q: [f32; 3], seed: u32) -> f32 {
    let f = q.map(f32::floor);
    let t = [0, 1, 2].map(|k| {
        let x = q[k] - f[k];
        x * x * (3.0 - 2.0 * x)
    });
    let c = f.map(|v| v as i32);
    let mut sum = 0.0;
    for corner in 0..8 {
        let o = [corner & 1, (corner >> 1) & 1, (corner >> 2) & 1];
        let mut w = 1.0;
        for k in 0..3 {
            w *= if o[k] == 1 { t[k] } else { 1.0 - t[k] };
        }
        sum += w * stain_hash(c[0] + o[0], c[1] + o[1], c[2] + o[2], seed);
    }
    sum
}

fn smooth(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Пятна куска `s` в точке `local` (оси куска детали, как [`Stain3::center`]).
pub fn stain_mix(s: &Solid3, local: [f32; 3]) -> StainMix {
    let mut m = StainMix::NONE;
    for st in &s.stains[..(s.stain_count as usize).min(MAX_STAINS)] {
        let r = st.radius.max(1e-4);
        let rel = [0, 1, 2].map(|k| (local[k] - st.center[k]) / r);
        let d = (rel[0] * rel[0] + rel[1] * rel[1] + rel[2] * rel[2]).sqrt();
        if d > 1.4 {
            continue;
        }
        // Рваный край: два слоя шума по точке в долях пятна.
        let q = rel.map(|v| v * 2.5);
        let q2 = rel.map(|v| v * 6.5 + 17.0);
        let edge = 0.65 * stain_noise(q, st.seed) + 0.35 * stain_noise(q2, st.seed ^ 0x9e37);
        let w = (1.0 - smooth(0.55, 1.0, d + 0.5 * (edge - 0.5))) * st.amount.clamp(0.0, 1.0);
        let tone = |c: [f32; 3], k: f32| [0, 1, 2].map(|i| 1.0 + (c[i] - 1.0) * k);
        let mul = match st.kind {
            StainKind::Blood => {
                m.wet = m.wet.max(0.9 * w);
                tone([0.42, 0.05, 0.04], w)
            }
            StainKind::Dirt => {
                m.rough += 0.25 * w;
                tone([0.55, 0.47, 0.38], 0.85 * w)
            }
            StainKind::Soot => {
                m.burn = m.burn.max(w);
                [1.0; 3]
            }
            StainKind::Water => {
                m.wet = m.wet.max(w);
                [1.0; 3]
            }
            StainKind::Scorch => {
                m.burn = m.burn.max(w * smooth(0.5, 0.75, d));
                [1.0; 3]
            }
        };
        m.color = [0, 1, 2].map(|i| m.color[i] * mul[i]);
    }
    m.rough = m.rough.min(0.5);
    m
}

/// Имена всех материалов Matsynth, как их пишут в файле.
pub fn matter_names() -> impl Iterator<Item = &'static str> {
    Matter::ALL.iter().map(|m| m.name())
}

fn matter_by_name(name: &str) -> Option<Matter> {
    Matter::ALL.iter().copied().find(|m| m.name() == name)
}

/// Имена почв Matsynth (`source: Earth`), как их пишут в файле.
pub fn earth_names() -> impl Iterator<Item = &'static str> {
    Earth::ALL.iter().map(|e| e.name())
}

impl SolidEntry {
    /// Проверка имени и чисел; ошибка — понятным текстом.
    pub fn resolve(&self) -> Result<Solid3, String> {
        if self.source == SolidSource::Earth {
            let Some(e) = Earth::ALL.iter().find(|e| e.name() == self.matter) else {
                let names: Vec<_> = earth_names().collect();
                return Err(format!(
                    "почвы «{}» нет; есть: {}",
                    self.matter,
                    names.join(", ")
                ));
            };
            return Ok(Solid3 {
                source: SolidSource::Earth,
                matter: e.id(),
                face: SolidFace::Finished,
                cut: SolidFace::Finished,
                along: SolidAlong::X,
                on: SolidOn::World,
                center: [0.0; 3],
                half: [0.0; 3],
                tint: [0.0; 3],
                burn: 0.0,
                wet: self.wet.clamp(0.0, 1.0),
                wear: self.wear.clamp(0.0, 1.0),
                seed: self.seed,
                stains: [Stain3::default(); MAX_STAINS],
                stain_count: 0,
                cover: self.cover.clamp(0.0, 1.0),
            });
        }
        let Some(m) = matter_by_name(&self.matter) else {
            let names: Vec<_> = matter_names().collect();
            return Err(format!(
                "сплошного материала «{}» нет; есть: {}",
                self.matter,
                names.join(", ")
            ));
        };
        let tint = match &self.tint {
            Some(c) => c.linear()?,
            None => m.tint(),
        };
        let half = match (self.size, self.on) {
            (Some(s), _) => piece_vector(s.map(|v| v.abs() * 0.5), self.along),
            // Размер детали — при расчёте ([`look_part`]; в шейдере — нули в записи).
            (None, SolidOn::Part) => [0.0; 3],
            (None, SolidOn::World) => [ENDLESS; 3],
        };
        Ok(Solid3 {
            source: self.source,
            matter: m.id(),
            face: self.face,
            cut: self.cut,
            along: self.along,
            on: self.on,
            center: self.center,
            half,
            tint,
            burn: self.burn.clamp(0.0, 1.0),
            wet: self.wet.clamp(0.0, 1.0),
            wear: self.wear.clamp(0.0, 1.0),
            seed: self.seed,
            stains: [Stain3::default(); MAX_STAINS],
            stain_count: 0,
            cover: 0.0,
        })
    }
}

/// Приставка имени материала glTF со сплошным материалом (Мт.4а).
pub const MODEL_PREFIX: &str = "matter:";

/// Сплошной материал из имени материала модели (Мт.4а): `matter:oak` или
/// `matter:oak,burn=0.3,wet=0.5,wear=0.2`. Так кисть IsoClay кладёт материал и его
/// ручки на часть треугольников, а сцене не нужно знать про каждую модель. `None` —
/// имя без приставки, ошибка — приставка есть, но имя или число не читается.
pub fn entry_from_model_name(name: &str) -> Option<Result<SolidEntry, String>> {
    let rest = name.strip_prefix(MODEL_PREFIX)?;
    let mut words = rest.split(',').map(str::trim);
    let matter = words.next().unwrap_or_default().to_string();
    let mut e: SolidEntry = match ron::from_str(&format!("(matter: {matter:?})")) {
        Ok(e) => e,
        Err(err) => return Some(Err(err.to_string())),
    };
    for w in words.filter(|w| !w.is_empty()) {
        let Some((key, value)) = w.split_once('=') else {
            return Some(Err(format!("«{w}»: нужно имя=число")));
        };
        let Ok(v) = value.trim().parse::<f32>() else {
            return Some(Err(format!("«{w}»: не число")));
        };
        let slot = match key.trim() {
            "burn" => &mut e.burn,
            "wet" => &mut e.wet,
            "wear" => &mut e.wear,
            other => return Some(Err(format!("«{other}»: есть burn, wet, wear"))),
        };
        *slot = v.clamp(0.0, 1.0);
    }
    Some(e.resolve().map(|_| e))
}

/// Имя материала модели для [`entry_from_model_name`]; нулевые ручки не пишутся.
pub fn model_name(matter: &str, burn: f32, wet: f32, wear: f32) -> String {
    let mut out = format!("{MODEL_PREFIX}{matter}");
    for (key, v) in [("burn", burn), ("wet", wet), ("wear", wear)] {
        if v > 0.005 {
            out.push_str(&format!(",{key}={v:.2}"));
        }
    }
    out
}

/// Средний цвет материала (линейный): простой вид, когда сплошные материалы выключены,
/// и цвет в программах, которые их не знают.
pub fn average_color(s: &Solid3) -> [f32; 3] {
    let mut world = *s;
    world.on = SolidOn::World;
    world.half = [ENDLESS; 3];
    let mut sum = [0.0f32; 3];
    let n = 64;
    for i in 0..n {
        let t = i as f32 / n as f32;
        let p = [
            t * 0.37,
            (t * 7.0).fract() * 0.21,
            (t * 13.0).fract() * 0.29,
        ];
        let c = look_world(&world, p, [0.0, 1.0, 0.0], 0.01).albedo;
        for k in 0..3 {
            sum[k] += c[k] / n as f32;
        }
    }
    sum
}

/// Включены ли сплошные материалы (галочка на панели). Выключены — у материалов их
/// простой цвет `color`: так видно, сколько стоит кадр с ними и без них.
pub static SOLID_MATERIALS: AtomicBool = AtomicBool::new(true);

/// Стоит ли галочка [`SOLID_MATERIALS`].
pub fn solid_materials() -> bool {
    SOLID_MATERIALS.load(Ordering::Relaxed)
}

/// Вектор мира в оси куска: x — вдоль волокна, y — поперёк, z — сквозь толщину
/// (+z — лицевая сторона). Как `solid_to_piece` в `include/solid_material.slang`.
pub fn piece_vector(v: [f32; 3], along: SolidAlong) -> [f32; 3] {
    match along {
        SolidAlong::X => [v[0], v[2], v[1]],
        SolidAlong::Y => [v[1], v[0], v[2]],
        SolidAlong::Z => [v[2], v[0], v[1]],
    }
}

/// Обратно: вектор куска в осях мира. Как `solid_from_piece` в шейдере.
pub fn world_vector(v: [f32; 3], along: SolidAlong) -> [f32; 3] {
    match along {
        SolidAlong::X => [v[0], v[2], v[1]],
        SolidAlong::Y => [v[1], v[0], v[2]],
        SolidAlong::Z => [v[1], v[2], v[0]],
    }
}

/// Точка и нормаль мира — в оси куска.
pub fn piece_point(s: &Solid3, p: [f32; 3], n: [f32; 3]) -> ([f32; 3], [f32; 3]) {
    let q = [p[0] - s.center[0], p[1] - s.center[1], p[2] - s.center[2]];
    (piece_vector(q, s.along), piece_vector(n, s.along))
}

/// Что видно в точке мира `p` с нормалью `n`, когда пиксель шириной `px` метров.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SolidLook {
    /// Линейный цвет; у голого металла — цвет его отражения.
    pub albedo: [f32; 3],
    /// Нормаль с мелким рельефом, в осях мира.
    pub normal: [f32; 3],
    pub rough: f32,
    /// 1 — голый металл.
    pub metal: f32,
}

/// Процессорный эталон почвы (`source: Earth`, Мт.5) в точке мира `p` с нормалью `n`;
/// `deep` — на сколько точка ниже нетронутой поверхности земли (м). В шейдере — ветка
/// почвы в `solid_any_raw` (`include/solid_material.slang`), `deep` — по нетронутым
/// высотам раздела земли (`terrain_untouched_height`).
pub fn look_earth(s: &Solid3, p: [f32; 3], n: [f32; 3], px: f32, deep: f32) -> SolidLook {
    let e = Earth::ALL[(s.matter as usize).min(Earth::ALL.len() - 1)];
    let l = matsynth::earth::look(
        e,
        &Here {
            p,
            n,
            deep,
            px,
            sat: s.wet,
            wear: s.wear,
            cover: s.cover,
            ..Here::default()
        },
    );
    SolidLook {
        albedo: l.albedo,
        normal: l.normal,
        rough: l.rough,
        metal: 0.0,
    }
}

/// Процессорный эталон куска в мире (`on: World`). У почвы — [`look_earth`] у самой
/// нетронутой поверхности.
pub fn look_world(s: &Solid3, p: [f32; 3], n: [f32; 3], px: f32) -> SolidLook {
    if s.source == SolidSource::Earth {
        return look_earth(s, p, n, px, 0.0);
    }
    let (q, qn) = piece_point(s, p, n);
    let local = [0, 1, 2].map(|k| p[k] - s.center[k]);
    let l = look_piece(s, s.face, q, qn, s.half, s.seed, px, stain_mix(s, local));
    SolidLook {
        normal: world_vector(l.normal, s.along),
        ..l
    }
}

/// Случайное число детали: номер предмета в сцене и первое слово команды детали в его
/// программе. Как `solid_part_key` в `include/solid_material.slang`.
pub fn part_key(object: u32, word: u32) -> u32 {
    object.wrapping_mul(0x9e37_79b1) ^ word.wrapping_mul(0x85eb_ca77)
}

/// Процессорный эталон куска в осях детали (`on: Part`, Мт.2): `frame` — оси детали
/// ([`crate::shape3d::part_frame`]), `key` — [`part_key`], `cut` — точка на грани выреза
/// ([`crate::shape3d::PartHit::cut`], Мт.3): у неё грань `s.cut`. Нормаль — в осях мира.
pub fn look_part(
    s: &Solid3,
    frame: &crate::shape3d::PartFrame,
    key: u32,
    cut: bool,
    p: [f32; 3],
    n: [f32; 3],
    px: f32,
) -> SolidLook {
    use glam::Vec3;
    let lp = frame.point(Vec3::from(p)) - Vec3::from(s.center);
    let ln = frame.vector(Vec3::from(n)).normalize_or_zero();
    let half = if s.half == [0.0; 3] {
        piece_vector(frame.half.to_array(), s.along)
    } else {
        s.half
    };
    let q = piece_vector(lp.to_array(), s.along);
    let qn = piece_vector(ln.to_array(), s.along);
    let face = if cut { s.cut } else { s.face };
    let mix = stain_mix(s, lp.to_array());
    let l = look_piece(s, face, q, qn, half, s.seed ^ key, px, mix);
    let local = Vec3::from(world_vector(l.normal, s.along));
    // Поворот строками: обратно — транспонированным.
    let r = frame.rot;
    let world = r[0] * local.x + r[1] * local.y + r[2] * local.z;
    SolidLook {
        normal: world.normalize_or_zero().to_array(),
        ..l
    }
}

/// Что видно в точке куска `q` с нормалью `qn` (оба в осях куска). Нормаль — в осях куска.
#[allow(clippy::too_many_arguments)]
fn look_piece(
    s: &Solid3,
    face: SolidFace,
    q: [f32; 3],
    qn: [f32; 3],
    half: [f32; 3],
    seed: u32,
    px: f32,
    mix: StainMix,
) -> SolidLook {
    let m = Matter::ALL[(s.matter as usize).min(Matter::ALL.len() - 1)];
    let at = At {
        p: q,
        n: qn,
        half,
        seed,
        px,
        face: match face {
            SolidFace::Finished => Face::Finished,
            SolidFace::Sawn => Face::Sawn,
            SolidFace::Broken => Face::Broken,
        },
        tint: Some(s.tint),
        burn: s.burn.max(mix.burn),
        wet: s.wet.max(mix.wet),
        wear: s.wear,
    };
    let l = look(m, &at);
    SolidLook {
        albedo: [0, 1, 2].map(|i| l.albedo[i] * mix.color[i]),
        normal: l.normal,
        rough: (l.rough + mix.rough).min(1.0),
        metal: l.metal,
    }
}

/// Слов в записи сплошного материала буфера сцены без пятен (с пятнами —
/// [`solid_record_len`]).
pub const SOLID_WORDS: usize = 12;

/// Запись для буфера сцены (12 слов): середина, полуразмер, краска — по три числа;
/// слово 9 — огонь, вода, износ по 10 бит (доли 0…1023); слово 10 — номер материала
/// (биты 0–7), грань (8–9), ось волокна (10–11), источник (12–15), бит 16 — кусок в
/// осях детали (`on: Part`), грань выреза (17–18, Мт.3); слово 11 — случайное число;
/// слово 12 — сколько пятен (Мт.8), за ним по [`STAIN_WORDS`] на пятно: середина (3
/// числа), радиус, вид (биты 0–3) и густота (биты 4–13, доли 0…1023), случайное число и
/// два запасных. У почвы (источник 1, Мт.5) ось волокна 3 — без поворота, слово 6 —
/// живой покров, огня нет. У `on: Part` середина — сдвиг в
/// осях детали, нулевой полуразмер — размер детали. Читает `solid_surface` в `include/solid_material.slang`.
pub fn solid_words(s: &Solid3) -> Vec<u32> {
    let unit = |v: f32| (v.clamp(0.0, 1.0) * 1023.0).round() as u32;
    let face_bits = |f: SolidFace| match f {
        SolidFace::Finished => 0u32,
        SolidFace::Sawn => 1,
        SolidFace::Broken => 2,
    };
    let face = face_bits(s.face);
    let cut = face_bits(s.cut);
    let along = match s.along {
        SolidAlong::X => 0,
        SolidAlong::Y => 1,
        SolidAlong::Z => 2,
    };
    let source = match s.source {
        SolidSource::Matsynth => 0,
        SolidSource::Earth => 1,
    };
    // У почвы — всегда мир без поворота (ось 3: точка куска = точка мира), слово 6 —
    // покров.
    let earth = s.source == SolidSource::Earth;
    let along = if earth { 3 } else { along };
    let tint0 = if earth { s.cover } else { s.tint[0] };
    let f = f32::to_bits;
    [
        f(s.center[0]),
        f(s.center[1]),
        f(s.center[2]),
        f(s.half[0]),
        f(s.half[1]),
        f(s.half[2]),
        f(tint0),
        f(s.tint[1]),
        f(s.tint[2]),
        unit(s.burn) | unit(s.wet) << 10 | unit(s.wear) << 20,
        (s.matter & 0xff)
            | face << 8
            | along << 10
            | source << 12
            | u32::from(s.on == SolidOn::Part) << 16
            | cut << 17,
        s.seed,
    ]
    .into_iter()
    .chain(std::iter::once(s.stain_count.min(MAX_STAINS as u32)))
    .chain(
        s.stains[..(s.stain_count as usize).min(MAX_STAINS)]
            .iter()
            .flat_map(|st| {
                [
                    f(st.center[0]),
                    f(st.center[1]),
                    f(st.center[2]),
                    f(st.radius),
                    st.kind.id() | unit(st.amount) << 4,
                    st.seed,
                    0,
                    0,
                ]
            }),
    )
    .collect()
}

/// Слов на одно пятно в записи сплошного материала.
pub const STAIN_WORDS: usize = 8;

/// Сколько слов займёт запись сплошного материала в буфере сцены.
pub fn solid_record_len(s: &Solid3) -> usize {
    SOLID_WORDS + 1 + STAIN_WORDS * (s.stain_count as usize).min(MAX_STAINS)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Мт.5: почва по имени, запись без поворота с покровом в слове 6; в раскопе
    /// (глубоко под нетронутой поверхностью) другой слой, чем наверху.
    #[test]
    fn earth_layers_change_with_depth() {
        let e: SolidEntry = ron::from_str("(source: Earth, matter: \"loam\", cover: 0.8)").unwrap();
        let s = e.resolve().unwrap();
        assert_eq!(s.source, SolidSource::Earth);
        assert_eq!(s.on, SolidOn::World);
        let w = solid_words(&s);
        assert_eq!(w.len(), SOLID_WORDS + 1);
        assert_eq!((w[10] >> 12) & 15, 1, "источник — почвы");
        assert_eq!((w[10] >> 10) & 3, 3, "без поворота");
        assert_eq!((w[10] >> 16) & 1, 0, "в мире");
        assert_eq!(f32::from_bits(w[6]), 0.8);
        let bad: SolidEntry = ron::from_str("(source: Earth, matter: \"pine\")").unwrap();
        assert!(bad.resolve().unwrap_err().contains("loam"));
        // Стенка траншеи: чем глубже, тем светлее и рыжее (подпочва), чем верх под травой.
        let bare = Solid3 { cover: 0.0, ..s };
        let wall = |deep: f32| {
            let mut sum = [0.0f32; 3];
            for k in 0..64 {
                let p = [3.0 + 0.031 * k as f32, -deep, 1.0 + 0.017 * k as f32];
                let l = look_earth(&bare, p, [1.0, 0.0, 0.0], 0.001, deep);
                (0..3).for_each(|i| sum[i] += l.albedo[i] / 64.0);
            }
            sum
        };
        let top = wall(0.02);
        let low = wall(0.9);
        assert!(low[0] > top[0] * 1.3, "верх {top:?}, низ {low:?}");
        // Покров зеленит верх.
        let lawn = look_earth(&s, [3.0, 0.0, 1.0], [0.0, 1.0, 0.0], 0.001, 0.0);
        assert!(lawn.albedo[1] > lawn.albedo[0], "трава {:?}", lawn.albedo);
        assert_eq!(
            look_world(&s, [3.0, 0.0, 1.0], [0.0, 1.0, 0.0], 0.001),
            lawn
        );
    }

    fn entry(matter: &str) -> SolidEntry {
        ron::from_str(&format!("(matter: \"{matter}\")")).expect("файл")
    }

    #[test]
    fn names_from_file_resolve_and_unknown_names_list_the_choice() {
        let s = entry("pine").resolve().expect("сосна");
        assert_eq!(s.matter, Matter::Pine.id());
        // По умолчанию кусок в осях детали и её размера.
        assert_eq!(s.on, SolidOn::Part);
        assert_eq!(s.half, [0.0; 3]);
        let world: SolidEntry = ron::from_str("(matter: \"pine\", on: World)").unwrap();
        assert_eq!(world.resolve().unwrap().half, [ENDLESS; 3]);
        let err = entry("ель").resolve().unwrap_err();
        assert!(err.contains("ель") && err.contains("pine") && err.contains("brick"));
        assert_eq!(matter_names().count(), 27);
    }

    #[test]
    fn piece_axes_turn_and_return() {
        for along in [SolidAlong::X, SolidAlong::Y, SolidAlong::Z] {
            let v = [1.0, 2.0, 3.0];
            assert_eq!(world_vector(piece_vector(v, along), along), v, "{along:?}");
        }
        // Доска вдоль X лежит лицом вверх: верх мира — лицевая сторона куска (+z).
        assert_eq!(
            piece_vector([0.0, 1.0, 0.0], SolidAlong::X),
            [0.0, 0.0, 1.0]
        );
        // Размер пишется по осям мира, кусок получает его в своих осях.
        let mut e = entry("pine");
        e.size = Some([2.0, 0.04, 0.2]);
        assert_eq!(e.resolve().unwrap().half, [1.0, 0.1, 0.02]);
    }

    #[test]
    fn the_world_look_is_the_library_look_in_piece_axes() {
        let mut e = entry("pine");
        e.center = [1.0, 0.5, -2.0];
        e.size = Some([2.4, 0.038, 0.09]);
        let s = e.resolve().unwrap();
        let world = look_world(&s, [1.4, 0.519, -1.99], [0.0, 1.0, 0.0], 0.0005);
        let lib = look(
            Matter::Pine,
            &At {
                p: [0.4, 0.01, 0.019],
                n: [0.0, 0.0, 1.0],
                half: [1.2, 0.045, 0.019],
                seed: 1,
                px: 0.0005,
                tint: Some(Matter::Pine.tint()),
                ..At::default()
            },
        );
        for k in 0..3 {
            assert!((world.albedo[k] - lib.albedo[k]).abs() < 1e-4);
        }
        assert!((world.normal[1] - lib.normal[2]).abs() < 1e-4);
    }

    #[test]
    fn the_part_pattern_turns_and_moves_with_the_part() {
        use crate::shape3d::{Shape3, compile, part_frame};
        use glam::Vec3;
        let board = Shape3::Box {
            size: [0.9, 0.2, 0.3],
            round: 0.0,
        };
        let a = compile(&board.clone().placed([0.0; 3], [0.0; 3])).unwrap();
        let b = compile(&board.placed([1.0, 2.0, -3.0], [10.0, 35.0, -20.0])).unwrap();
        let s = entry("pine").resolve().unwrap();
        let (fa, fb) = (part_frame(&a.words, 0), part_frame(&b.words, 0));
        assert!((fb.half - Vec3::new(0.45, 0.1, 0.15)).length() < 1e-5);
        // Точка на верхней грани в осях доски и та же точка повёрнутой доски в мире.
        let local = Vec3::new(0.2, 0.1, 0.05);
        let back = |f: &crate::shape3d::PartFrame, v: Vec3| {
            f.rot[0] * v.x + f.rot[1] * v.y + f.rot[2] * v.z
        };
        let pa = back(&fa, local - fa.shift);
        let pb = back(&fb, local - fb.shift);
        assert!(b.distance(pb).0.abs() < 1e-4, "точка на доске");
        let index = |h: Option<crate::shape3d::PartHit>| h.map(|h| (h.index, h.cut));
        assert_eq!(
            (index(a.part_at(pa)), index(b.part_at(pb))),
            (Some((0, false)), Some((0, false)))
        );
        let up = Vec3::Y;
        let la = look_part(&s, &fa, 7, false, pa.to_array(), up.to_array(), 0.0005);
        let lb = look_part(
            &s,
            &fb,
            7,
            false,
            pb.to_array(),
            back(&fb, up).to_array(),
            0.0005,
        );
        for k in 0..3 {
            assert!((la.albedo[k] - lb.albedo[k]).abs() < 1e-3, "{la:?} {lb:?}");
        }
        // Рельеф повёрнут вместе с доской.
        let nb = Vec3::from(lb.normal);
        assert!((nb - back(&fb, Vec3::from(la.normal))).length() < 1e-3);
        // Другая деталь (другое число детали) — другой рисунок.
        let other = look_part(
            &s,
            &fa,
            part_key(3, 0),
            false,
            pa.to_array(),
            up.to_array(),
            0.0005,
        );
        assert_ne!(other.albedo, la.albedo);
    }

    #[test]
    fn the_cut_face_belongs_to_the_base_part() {
        use crate::shape3d::{Shape3, compile};
        use glam::Vec3;
        let cut = compile(&Shape3::Subtract {
            base: Box::new(Shape3::Box {
                size: [0.9, 0.2, 0.3],
                round: 0.0,
            }),
            cut: vec![Shape3::Sphere { radius: 0.12 }.at([0.3, 0.1, 0.0])],
            smooth: 0.0,
        })
        .unwrap();
        // Дно выреза — поверхность шара, а кусок — доски (первая команда), и это срез.
        let p = Vec3::new(0.3, -0.02, 0.0);
        assert!(cut.distance(p).0.abs() < 1e-4);
        let hit = cut.part_at(p).unwrap();
        assert_eq!((hit.index, hit.cut), (0, true));
        // Верх доски вдали от выреза — её собственная грань.
        let top = cut.part_at(Vec3::new(-0.3, 0.1, 0.0)).unwrap();
        assert_eq!((top.index, top.cut), (0, false));
    }

    #[test]
    fn the_cut_face_is_sawn_or_broken_as_the_material_says() {
        use crate::shape3d::{Shape3, compile, part_frame};
        use glam::Vec3;
        let shape = compile(&Shape3::Intersect {
            shapes: vec![
                Shape3::Box {
                    size: [0.9, 0.2, 0.3],
                    round: 0.0,
                },
                // Торец доски срезан плоской стенкой большого бруса.
                Shape3::Box {
                    size: [0.8, 1.0, 1.0],
                    round: 0.0,
                }
                .at([-0.05, 0.0, 0.0]),
            ],
            smooth: 0.0,
        })
        .unwrap();
        // Торец x = 0,35 дал второй брус: это срез.
        let p = Vec3::new(0.35, 0.03, 0.04);
        assert!(shape.distance(p).0.abs() < 1e-4);
        let hit = shape.part_at(p).unwrap();
        assert!(hit.cut);
        let frame = part_frame(&shape.words, hit.index);
        let n = [1.0, 0.0, 0.0];
        let look = |cut: SolidFace, on_cut: bool| {
            let mut e = entry("pine");
            e.cut = cut;
            let s = e.resolve().unwrap();
            look_part(&s, &frame, 5, on_cut, p.to_array(), n, 0.0005)
        };
        // По умолчанию срез распилен, а «сломано» выглядит иначе.
        assert_eq!(entry("pine").resolve().unwrap().cut, SolidFace::Sawn);
        let sawn = look(SolidFace::Sawn, true);
        assert_ne!(sawn, look(SolidFace::Broken, true));
        assert_ne!(sawn, look(SolidFace::Sawn, false), "своя грань — строганая");
        // Точно как сама библиотека с гранью «распилено».
        let mut e = entry("pine");
        e.face = SolidFace::Sawn;
        assert_eq!(
            sawn,
            look_part(
                &e.resolve().unwrap(),
                &frame,
                5,
                false,
                p.to_array(),
                n,
                0.0005
            )
        );
    }

    #[test]
    fn fire_and_water_change_the_look() {
        let p = [0.3, 0.0, 0.1];
        let n = [0.0, 1.0, 0.0];
        let fresh = look_world(&entry("pine").resolve().unwrap(), p, n, 0.001);
        let mut burnt = entry("pine");
        burnt.burn = 1.0;
        let burnt = look_world(&burnt.resolve().unwrap(), p, n, 0.001);
        let mut wet = entry("concrete");
        let dry = look_world(&wet.resolve().unwrap(), p, n, 0.001);
        wet.wet = 1.0;
        let wet = look_world(&wet.resolve().unwrap(), p, n, 0.001);
        let sum = |l: SolidLook| l.albedo.iter().sum::<f32>();
        assert!(sum(burnt) < sum(fresh) * 0.5, "обугленное темнее");
        assert!(sum(wet) < sum(dry), "мокрое темнее");
    }

    #[test]
    fn words_pack_numbers_the_shader_unpacks() {
        let mut e = entry("mill_steel");
        e.burn = 0.5;
        e.wet = 1.0;
        e.face = SolidFace::Sawn;
        e.along = SolidAlong::Z;
        e.seed = 77;
        let s = e.resolve().unwrap();
        let w = solid_words(&s);
        assert_eq!((w[10] >> 16) & 1, 1, "по умолчанию в осях детали");
        assert_eq!(w[9] & 1023, 512);
        assert_eq!((w[9] >> 10) & 1023, 1023);
        assert_eq!(w[10] & 0xff, Matter::MillSteel.id());
        assert_eq!((w[10] >> 8) & 3, 1);
        assert_eq!((w[10] >> 10) & 3, 2);
        assert_eq!((w[10] >> 17) & 3, 1, "грань выреза по умолчанию распилена");
        assert_eq!(w[11], 77);
        assert_eq!(f32::from_bits(w[6]), Matter::MillSteel.tint()[0]);
    }

    #[test]
    fn the_scene_buffer_points_the_material_at_its_record() {
        use crate::shape3d::{MATERIAL_SOLID, MATERIAL_WORDS, Material3, pack_scene};
        let plain = Material3 {
            color: [0.5; 3],
            glow: 0.0,
            grid: false,
            texture: 0,
            shine: 0.0,
            rough: 0.0,
            bulb: false,
            solid: None,
            maps: Default::default(),
        };
        let solid = entry("brick").resolve().unwrap();
        let board = Material3 {
            solid: Some(solid),
            maps: Default::default(),
            ..plain
        };
        let w = pack_scene(&[], &[plain, board], &[]);
        let m = w[2] as usize + MATERIAL_WORDS;
        assert_ne!(w[m + 3] & MATERIAL_SOLID, 0);
        assert_eq!(w[w[2] as usize + 3] & MATERIAL_SOLID, 0);
        let at = w[m + 5] as usize;
        assert_eq!(w[at..at + solid_record_len(&solid)], solid_words(&solid));
        // Галочка выключена: флага нет, а раскладка та же.
        SOLID_MATERIALS.store(false, Ordering::Relaxed);
        let off = pack_scene(&[], &[plain, board], &[]);
        SOLID_MATERIALS.store(true, Ordering::Relaxed);
        assert_eq!(off[m + 3] & MATERIAL_SOLID, 0);
        assert_eq!(off.len(), w.len());
    }

    #[test]
    fn model_material_names_carry_matter_and_knobs() {
        assert!(entry_from_model_name("доска").is_none());
        let e = entry_from_model_name("matter:oak,burn=0.4,wet=1")
            .unwrap()
            .unwrap();
        assert_eq!(
            (e.matter.as_str(), e.burn, e.wet, e.wear),
            ("oak", 0.4, 1.0, 0.0)
        );
        assert!(entry_from_model_name("matter:тесто").unwrap().is_err());
        assert!(entry_from_model_name("matter:oak,soot=1").unwrap().is_err());
        let name = model_name("pine", 0.0, 0.5, 0.25);
        assert_eq!(name, "matter:pine,wet=0.50,wear=0.25");
        let back = entry_from_model_name(&name).unwrap().unwrap();
        assert_eq!((back.wet, back.wear), (0.5, 0.25));
        // Обгоревшее темнее нового.
        let light = |n: &str| {
            let c = average_color(
                &entry_from_model_name(n)
                    .unwrap()
                    .unwrap()
                    .resolve()
                    .unwrap(),
            );
            c[0] + c[1] + c[2]
        };
        assert!(light("matter:pine,burn=1") < light("matter:pine") * 0.7);
    }
}
