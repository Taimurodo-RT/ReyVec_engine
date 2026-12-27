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

use matsynth::solid::{At, Face, Matter, look};
use serde::{Deserialize, Serialize};

use crate::material_file::Color3;

/// Откуда материал. Сейчас один источник; новый добавляется вариантом и веткой в
/// `include/solid_material.slang` (слово 10 записи, биты 12–15), сцены не меняются.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub enum SolidSource {
    /// Matsynth: 27 строительных материалов (дерево, кирпич, бетон, металлы, ткани…).
    #[default]
    Matsynth,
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
}

fn one() -> u32 {
    1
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
}

/// Имена всех материалов Matsynth, как их пишут в файле.
pub fn matter_names() -> impl Iterator<Item = &'static str> {
    Matter::ALL.iter().map(|m| m.name())
}

fn matter_by_name(name: &str) -> Option<Matter> {
    Matter::ALL.iter().copied().find(|m| m.name() == name)
}

impl SolidEntry {
    /// Проверка имени и чисел; ошибка — понятным текстом.
    pub fn resolve(&self) -> Result<Solid3, String> {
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
            along: self.along,
            on: self.on,
            center: self.center,
            half,
            tint,
            burn: self.burn.clamp(0.0, 1.0),
            wet: self.wet.clamp(0.0, 1.0),
            wear: self.wear.clamp(0.0, 1.0),
            seed: self.seed,
        })
    }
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

/// Процессорный эталон куска в мире (`on: World`).
pub fn look_world(s: &Solid3, p: [f32; 3], n: [f32; 3], px: f32) -> SolidLook {
    let (q, qn) = piece_point(s, p, n);
    let l = look_piece(s, q, qn, s.half, s.seed, px);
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
/// ([`crate::shape3d::part_frame`]), `key` — [`part_key`]. Нормаль — в осях мира.
pub fn look_part(
    s: &Solid3,
    frame: &crate::shape3d::PartFrame,
    key: u32,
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
    let l = look_piece(s, q, qn, half, s.seed ^ key, px);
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
fn look_piece(
    s: &Solid3,
    q: [f32; 3],
    qn: [f32; 3],
    half: [f32; 3],
    seed: u32,
    px: f32,
) -> SolidLook {
    let m = Matter::ALL[(s.matter as usize).min(Matter::ALL.len() - 1)];
    let at = At {
        p: q,
        n: qn,
        half,
        seed,
        px,
        face: match s.face {
            SolidFace::Finished => Face::Finished,
            SolidFace::Sawn => Face::Sawn,
            SolidFace::Broken => Face::Broken,
        },
        tint: Some(s.tint),
        burn: s.burn,
        wet: s.wet,
        wear: s.wear,
    };
    let l = look(m, &at);
    SolidLook {
        albedo: l.albedo,
        normal: l.normal,
        rough: l.rough,
        metal: l.metal,
    }
}

/// Слов в записи сплошного материала буфера сцены.
pub const SOLID_WORDS: usize = 12;

/// Запись для буфера сцены (12 слов): середина, полуразмер, краска — по три числа;
/// слово 9 — огонь, вода, износ по 10 бит (доли 0…1023); слово 10 — номер материала
/// (биты 0–7), грань (8–9), ось волокна (10–11), источник (12–15), бит 16 — кусок в
/// осях детали (`on: Part`); слово 11 — случайное число. У `on: Part` середина — сдвиг в
/// осях детали, нулевой полуразмер — размер детали. Читает `solid_surface` в `include/solid_material.slang`.
pub fn solid_words(s: &Solid3) -> [u32; SOLID_WORDS] {
    let unit = |v: f32| (v.clamp(0.0, 1.0) * 1023.0).round() as u32;
    let face = match s.face {
        SolidFace::Finished => 0,
        SolidFace::Sawn => 1,
        SolidFace::Broken => 2,
    };
    let along = match s.along {
        SolidAlong::X => 0,
        SolidAlong::Y => 1,
        SolidAlong::Z => 2,
    };
    let source = match s.source {
        SolidSource::Matsynth => 0,
    };
    let f = f32::to_bits;
    [
        f(s.center[0]),
        f(s.center[1]),
        f(s.center[2]),
        f(s.half[0]),
        f(s.half[1]),
        f(s.half[2]),
        f(s.tint[0]),
        f(s.tint[1]),
        f(s.tint[2]),
        unit(s.burn) | unit(s.wet) << 10 | unit(s.wear) << 20,
        (s.matter & 0xff)
            | face << 8
            | along << 10
            | source << 12
            | u32::from(s.on == SolidOn::Part) << 16,
        s.seed,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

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
        assert_eq!((a.part_at(pa), b.part_at(pb)), (Some(0), Some(0)));
        let up = Vec3::Y;
        let la = look_part(&s, &fa, 7, pa.to_array(), up.to_array(), 0.0005);
        let lb = look_part(&s, &fb, 7, pb.to_array(), back(&fb, up).to_array(), 0.0005);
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
        // Дно выреза — поверхность шара, а кусок — доски (первая команда).
        let p = Vec3::new(0.3, -0.02, 0.0);
        assert!(cut.distance(p).0.abs() < 1e-4);
        assert_eq!(cut.part_at(p), Some(0));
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
        assert_eq!(w[11], 77);
        assert_eq!(f32::from_bits(w[6]), Matter::MillSteel.tint()[0]);
    }

    #[test]
    fn the_scene_buffer_points_the_material_at_its_record() {
        use crate::shape3d::{MATERIAL_SOLID, Material3, pack_scene};
        let plain = Material3 {
            color: [0.5; 3],
            glow: 0.0,
            grid: false,
            texture: 0,
            shine: 0.0,
            rough: 0.0,
            bulb: false,
            solid: None,
        };
        let solid = entry("brick").resolve().unwrap();
        let board = Material3 {
            solid: Some(solid),
            ..plain
        };
        let w = pack_scene(&[], &[plain, board], &[]);
        let m = w[2] as usize + 8;
        assert_ne!(w[m + 3] & MATERIAL_SOLID, 0);
        assert_eq!(w[w[2] as usize + 3] & MATERIAL_SOLID, 0);
        let at = w[m + 5] as usize;
        assert_eq!(w[at..at + SOLID_WORDS], solid_words(&solid));
        // Галочка выключена: флага нет, а раскладка та же.
        SOLID_MATERIALS.store(false, Ordering::Relaxed);
        let off = pack_scene(&[], &[plain, board], &[]);
        SOLID_MATERIALS.store(true, Ordering::Relaxed);
        assert_eq!(off[m + 3] & MATERIAL_SOLID, 0);
        assert_eq!(off.len(), w.len());
    }
}
