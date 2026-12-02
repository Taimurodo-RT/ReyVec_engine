//! Вода движка (этап 10): несколько способов, у каждого своё место (решение 0026 после
//! стенда 10.5). Здесь общая основа:
//!
//! - [`Water`] — один водоём одним из способов: [`Still`] (спокойная, уровень),
//!   [`Cells`] (клетки 2D: течёт вниз и вбок, давит вверх, как в Terraria),
//!   [`Pipes`] (высотное поле 3D «виртуальные трубы», Mei и др. 2007).
//! - Общий вопрос [`Water::sample`]: «точка в воде? насколько глубоко, куда течёт» — один
//!   и тот же для тел, героя и частиц, каким бы способом вода ни считалась.
//! - Общее сохранение [`Water::save`] / [`Water::load`]: подвижное состояние водоёма в
//!   байтах (повторы сжаты), для файла сохранения 9.12.
//! - Описание водоёма в файле сцены [`WaterDesc`] (RON).
//!
//! Всё здесь считается на процессоре. Клетки на видеокарте — отдельный проход в
//! `reyvec-gpu` (10.5б), с теми же правилами: эталоном служит этот код.
//!
//! Оси: в 2D `x` вправо, `y` вверх; в 3D `y` вверх, вода лежит слоем на плоскости `x`–`z`.

mod cells;
mod pipes;
mod ripples;
mod save;
mod still;

pub use cells::Cells;
pub use pipes::Pipes;
pub use still::Still;

use serde::Deserialize;

/// Ответ воды в точке: где поверхность над точкой, насколько точка под ней и куда течёт.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Sample {
    /// Высота поверхности воды над точкой, м (`y`).
    pub surface: f32,
    /// Глубина точки под поверхностью, м (`surface - y`, больше нуля).
    pub depth: f32,
    /// Скорость течения, м/с (в 2D `z` — ноль).
    pub flow: [f32; 3],
}

/// Кусок 2D-воды для рисования (10.10): от `x[0]` до `x[1]`, снизу ровно по `bottom`,
/// сверху от `top[0]` слева до `top[1]` справа. `open` — верх открыт воздуху (по нему
/// рисуется светлая кромка).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Slice {
    pub x: [f32; 2],
    pub bottom: f32,
    pub top: [f32; 2],
    pub open: bool,
}

/// Числа водоёма для панели и стенда.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Stats {
    /// Клеток всего (у спокойной воды — 0).
    pub cells: usize,
    /// Клеток в неспящих кусках (считались на последнем шаге).
    pub awake: usize,
    /// Воды всего, м² в 2D (клетки) или м³ в 3D (высотное поле).
    pub volume: f64,
    /// Подшагов на последнем шаге (у высотного поля по условию устойчивости).
    pub substeps: u32,
}

/// Водоём одним из способов.
#[derive(Clone, Debug)]
pub enum Water {
    Still(Still),
    Cells(Cells),
    Pipes(Pipes),
}

impl Water {
    /// Водоём по описанию из файла сцены.
    pub fn from_desc(desc: &WaterDesc) -> Result<Self, String> {
        Ok(match desc {
            WaterDesc::Still {
                x,
                z,
                bottom,
                level,
            } => Water::Still(Still::new(*x, *z, *bottom, *level)),
            WaterDesc::Cells { at, cell, picture } => {
                Water::Cells(Cells::from_picture(*at, *cell, picture)?)
            }
            WaterDesc::Pipes {
                at,
                cell,
                size,
                ground,
                fill,
                springs,
            } => {
                let mut p = Pipes::new(*at, *cell, *size);
                if let Some(g) = ground {
                    if g.len() != size.0 * size.1 {
                        return Err(format!(
                            "вода Pipes: ground — {} чисел, а клеток {} × {} = {}",
                            g.len(),
                            size.0,
                            size.1,
                            size.0 * size.1
                        ));
                    }
                    p.set_ground(g);
                }
                for f in fill {
                    p.fill(f.from, f.to, f.level);
                }
                for s in springs {
                    p.add_spring(s.at, s.rate);
                }
                Water::Pipes(p)
            }
        })
    }

    /// Шаг воды на `dt` секунд. Спокойная вода считает только рябь, пока она идёт.
    pub fn step(&mut self, dt: f32) {
        match self {
            Water::Still(s) => s.step(dt),
            Water::Cells(c) => c.step(dt),
            Water::Pipes(p) => p.step(dt),
        }
    }

    /// Точка `at` в воде? Тогда где поверхность, глубина и течение. В 2D `at[2]` не важна.
    pub fn sample(&self, at: [f32; 3]) -> Option<Sample> {
        match self {
            Water::Still(s) => s.sample(at),
            Water::Cells(c) => c.sample(at),
            Water::Pipes(p) => p.sample(at),
        }
    }

    /// Вода для рисования в 2D: прямоугольники `[x0, y0, x1, y1]` в метрах. Высотное
    /// поле 3D в 2D не рисуется.
    pub fn rects(&self, out: &mut Vec<[f32; 4]>) {
        match self {
            Water::Still(s) => s.rects(out),
            Water::Cells(c) => c.rects(out),
            Water::Pipes(_) => {}
        }
    }

    /// Толчок поверхности в точке `x` со скоростью `speed` (вниз — меньше 0): в воду
    /// упало тело или прыгнул герой. Рябь у спокойной воды (10.8) и у клеток (10.10).
    pub fn splash(&mut self, x: f32, speed: f32) {
        match self {
            Water::Still(s) => s.splash(x, speed),
            Water::Cells(c) => c.splash(x, speed),
            Water::Pipes(_) => {}
        }
    }

    /// Забрать до `area` м² воды у точки `at` (насос, 10.12; только 2D). Возвращает,
    /// сколько забрано.
    pub fn take(&mut self, at: [f32; 2], area: f32) -> f32 {
        match self {
            Water::Still(s) => s.take(at, area),
            Water::Cells(c) => c.take(at, area),
            Water::Pipes(_) => 0.0,
        }
    }

    /// Добавить `area` м² воды в точке `at` (насос, 10.12; только 2D). Возвращает,
    /// сколько добавлено.
    pub fn give(&mut self, at: [f32; 2], area: f32) -> f32 {
        match self {
            Water::Still(s) => s.give(at, area),
            Water::Cells(c) => c.give(at, area),
            Water::Pipes(_) => 0.0,
        }
    }

    /// Вода для рисования в 2D гладко (10.10): срезы с наклонным верхом.
    pub fn slices(&self, out: &mut Vec<Slice>) {
        match self {
            Water::Still(s) => s.slices(out),
            Water::Cells(c) => c.slices(out),
            Water::Pipes(_) => {}
        }
    }

    pub fn stats(&self) -> Stats {
        match self {
            Water::Still(_) => Stats::default(),
            Water::Cells(c) => c.stats(),
            Water::Pipes(p) => p.stats(),
        }
    }

    /// Подвижное состояние водоёма в байтах. Устройство (стены, дно, родники) не
    /// сохраняется: оно берётся из файла сцены, поэтому [`Water::load`] кладёт байты в
    /// водоём, собранный из того же описания.
    pub fn save(&self) -> Vec<u8> {
        match self {
            Water::Still(s) => save::write(save::STILL, &[1, 1], &[s.level()]),
            Water::Cells(c) => c.save(),
            Water::Pipes(p) => p.save(),
        }
    }

    /// Вернуть состояние из [`Water::save`]. Ошибка, если байты от водоёма другого
    /// способа или размера: тогда водоём остаётся как был.
    pub fn load(&mut self, bytes: &[u8]) -> Result<(), String> {
        match self {
            Water::Still(s) => {
                let v = save::read(bytes, save::STILL, [1, 1])?;
                s.set_level(v[0]);
                Ok(())
            }
            Water::Cells(c) => c.load(bytes),
            Water::Pipes(p) => p.load(bytes),
        }
    }
}

/// Водоём в файле сцены.
///
/// ```ron
/// // Пруд: уровень 1,2 м между x = -3 и 3, дно на 0.
/// Still(x: (-3.0, 3.0), bottom: 0.0, level: 1.2)
/// // Клетки 2D рисунком: # стена, ~ вода, . пусто, S родник, O сток. Верхняя строка сверху.
/// Cells(at: (0.0, 0.0), cell: 0.1, picture: ["#....#", "#~~..#", "######"])
/// // Высотное поле 3D: 64 × 64 клетки по 0,5 м, бассейн налит до 1 м, родник.
/// Pipes(at: (0.0, 0.0), cell: 0.5, size: (64, 64),
///       fill: [(from: (0.0, 0.0), to: (10.0, 32.0), level: 1.0)],
///       springs: [(at: (5.0, 5.0), rate: 0.2)])
/// ```
#[derive(Clone, Debug, Deserialize, PartialEq)]
pub enum WaterDesc {
    /// Спокойная вода (способ 1 в 2D, основа способа 7 в 3D): уровень в прямоугольнике.
    Still {
        /// Где по `x`, от и до.
        x: (f32, f32),
        /// Где по `z` (3D); без него — 2D, `z` не проверяется.
        #[serde(default)]
        z: Option<(f32, f32)>,
        /// Дно, м: ниже воды нет.
        bottom: f32,
        /// Уровень поверхности, м.
        level: f32,
    },
    /// Клетки 2D (способ 2).
    Cells {
        /// Левый нижний угол сетки, м.
        at: (f32, f32),
        /// Сторона клетки, м.
        cell: f32,
        /// Рисунок сетки, строки сверху вниз.
        picture: Vec<String>,
    },
    /// Высотное поле 3D (способ 4).
    Pipes {
        /// Угол сетки (`x`, `z`), м.
        at: (f32, f32),
        /// Сторона клетки, м.
        cell: f32,
        /// Клеток по `x` и по `z`.
        size: (usize, usize),
        /// Высота дна по клеткам (строки по `z`, в строке по `x`); без неё дно плоское на 0.
        #[serde(default)]
        ground: Option<Vec<f32>>,
        /// Налить до уровня в прямоугольнике (`x`, `z`).
        #[serde(default)]
        fill: Vec<FillDesc>,
        /// Родники.
        #[serde(default)]
        springs: Vec<SpringDesc>,
    },
}

/// Налить высотное поле до `level` в прямоугольнике от `from` до `to` (`x`, `z`).
#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct FillDesc {
    pub from: (f32, f32),
    pub to: (f32, f32),
    pub level: f32,
}

/// Родник высотного поля: `rate` м³/с в точке `at` (`x`, `z`).
#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct SpringDesc {
    pub at: (f32, f32),
    pub rate: f32,
}

/// Несколько водоёмов сцены: точку спрашивают у всех, ответ первого, в котором она.
#[derive(Clone, Debug, Default)]
pub struct Waters {
    pub list: Vec<(String, Water)>,
}

impl Waters {
    pub fn step(&mut self, dt: f32) {
        for (_, w) in &mut self.list {
            w.step(dt);
        }
    }

    pub fn sample(&self, at: [f32; 3]) -> Option<Sample> {
        self.list.iter().find_map(|(_, w)| w.sample(at))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scene_file_descriptions_build_every_method() {
        let text = r#######"[
            Still(x: (-3.0, 3.0), bottom: 0.0, level: 1.2),
            Cells(at: (0.0, 0.0), cell: 0.1, picture: ["#....#", "#~~..#", "######"]),
            Pipes(at: (0.0, 0.0), cell: 0.5, size: (8, 8),
                  fill: [(from: (0.0, 0.0), to: (2.0, 4.0), level: 1.0)],
                  springs: [(at: (1.0, 1.0), rate: 0.2)]),
        ]"#######;
        let descs: Vec<WaterDesc> = ron::from_str(text).expect("RON");
        let waters: Vec<Water> = descs
            .iter()
            .map(|d| Water::from_desc(d).expect("водоём"))
            .collect();
        assert!(matches!(waters[0], Water::Still(_)));
        assert!(matches!(waters[1], Water::Cells(_)));
        assert!(matches!(waters[2], Water::Pipes(_)));
        // Пруд: точка на 0,5 м — глубина 0,7.
        let s = waters[0].sample([0.0, 0.5, 9.0]).expect("в пруду");
        assert!((s.depth - 0.7).abs() < 1e-6);
        assert!(waters[0].sample([0.0, 1.3, 0.0]).is_none());
        assert!(waters[0].sample([4.0, 0.5, 0.0]).is_none());
        let bad = WaterDesc::Pipes {
            at: (0.0, 0.0),
            cell: 1.0,
            size: (2, 2),
            ground: Some(vec![0.0; 3]),
            fill: vec![],
            springs: vec![],
        };
        let e = Water::from_desc(&bad).expect_err("мало чисел дна");
        assert!(e.contains("3 чисел"), "{e}");
    }

    #[test]
    fn water_is_drawn_as_column_rects() {
        let cells = WaterDesc::Cells {
            at: (1.0, 2.0),
            cell: 0.5,
            picture: vec!["#..#".into(), "#~.#".into(), "#~~#".into(), "####".into()],
        };
        let mut out = Vec::new();
        Water::from_desc(&cells).expect("клетки").rects(&mut out);
        assert_eq!(out, vec![[1.5, 2.5, 2.0, 3.5], [2.0, 2.5, 2.5, 3.0]]);
        out.clear();
        let still = WaterDesc::Still {
            x: (0.0, 2.0),
            z: None,
            bottom: -1.0,
            level: 0.5,
        };
        Water::from_desc(&still).expect("пруд").rects(&mut out);
        assert_eq!(out, vec![[0.0, -1.0, 2.0, 0.5]]);
    }

    #[test]
    fn every_method_saves_and_loads() {
        let descs = [
            WaterDesc::Still {
                x: (0.0, 1.0),
                z: None,
                bottom: 0.0,
                level: 0.5,
            },
            WaterDesc::Cells {
                at: (0.0, 0.0),
                cell: 0.1,
                picture: vec!["#.....#".into(), "#~~~..#".into(), "#######".into()],
            },
            WaterDesc::Pipes {
                at: (0.0, 0.0),
                cell: 0.5,
                size: (8, 4),
                ground: None,
                fill: vec![FillDesc {
                    from: (0.0, 0.0),
                    to: (1.0, 2.0),
                    level: 1.0,
                }],
                springs: vec![],
            },
        ];
        for d in &descs {
            let mut a = Water::from_desc(d).expect("водоём");
            for _ in 0..20 {
                a.step(1.0 / 60.0);
            }
            if let Water::Still(s) = &mut a {
                s.set_level(0.8);
            }
            let bytes = a.save();
            let mut b = Water::from_desc(d).expect("водоём");
            b.load(&bytes).expect("загрузка");
            assert_eq!(a.stats().volume, b.stats().volume, "{d:?}");
            for x in 0..10 {
                let at = [x as f32 * 0.1 + 0.05, 0.12, 0.3];
                assert_eq!(
                    a.sample(at).map(|s| s.surface),
                    b.sample(at).map(|s| s.surface),
                    "{d:?} {at:?}"
                );
            }
        }
        // Байты чужого способа не подходят.
        let cells = Water::from_desc(&descs[1]).expect("клетки").save();
        let mut pipes = Water::from_desc(&descs[2]).expect("поле");
        assert!(pipes.load(&cells).is_err());
        assert!(pipes.load(&cells[..3]).is_err());
    }
}
