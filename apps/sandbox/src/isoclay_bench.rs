//! Замер стенда IsoClay (этап С.0, `docs/roadmap/isoclay.md`): сцена
//! `scenes/3d/modeller-bench.rspace`, по модели на подставке. Камера по очереди встаёт у
//! каждой подставки с четырёх точек, в каждом из четырёх режимов рисования, и средние
//! времена видеокарты складываются в таблицу. Запуск: `zamer-isoclay.bat` (или
//! `--isoclay-bench <файл.txt>` вместе с `--space-file`). Время сцены на замер замирает.

use reyvec_app::{Camera3D, GpuFrameTimings, Vec3};

/// Модели на подставках по порядку — как в шапке сцены (проверяет тест ниже).
pub const MODELS: [&str; 15] = [
    "бочка",
    "растение",
    "здание",
    "механизм",
    "камень",
    "нагрузка-16-гладкая",
    "нагрузка-16-гранёная",
    "нагрузка-64-гладкая",
    "нагрузка-64-гранёная",
    "нагрузка-256-гладкая",
    "нагрузка-256-гранёная",
    "нагрузка-1024-гладкая",
    "нагрузка-1024-гранёная",
    "нагрузка-4096-гладкая",
    "нагрузка-4096-гранёная",
];

/// Метров между подставками вдоль X (`STEP` в `scenes/3d/modeller-bench.py`).
pub const STATION_STEP: f32 = 10.0;
/// Середина коробки модели над полом: подставка 0,2 м, коробка модели 2 м.
const BOX_MIDDLE_Y: f32 = 1.2;

/// Точки камеры: подпись, азимут и высота в градусах, доля расстояния.
const VIEWS: [(&str, f32, f32, f32); 4] = [
    ("спереди", 35.0, 20.0, 1.0),
    ("сбоку", 125.0, 8.0, 1.0),
    ("сверху", 240.0, 60.0, 1.0),
    ("вблизи", 320.0, 15.0, 0.5),
];
/// Расстояние от середины коробки: коробка модели (радиус 1,7 м) целиком в кадре 60°.
const DISTANCE: f32 = 3.4;

/// Режим рисования на время замера.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mode {
    pub label: &'static str,
    /// Границы частей внутри моделей (М.1).
    pub part_bounds: bool,
    /// Детали моделей — отдельные предметы (М.1б).
    pub split_parts: bool,
    /// Модели сеткой треугольников (как на слабой видеокарте).
    pub triangles: bool,
}

pub const MODES: [Mode; 4] = [
    Mode {
        label: "сейчас",
        part_bounds: true,
        split_parts: true,
        triangles: false,
    },
    Mode {
        label: "без границ частей",
        part_bounds: false,
        split_parts: true,
        triangles: false,
    },
    Mode {
        label: "без деталей-предметов",
        part_bounds: true,
        split_parts: false,
        triangles: false,
    },
    Mode {
        label: "треугольники",
        part_bounds: true,
        split_parts: true,
        triangles: true,
    },
];

/// Кадров после перестановки камеры, которые не считаются (замеры видеокарты приходят с
/// опозданием на кадры в полёте).
const WARMUP: u32 = 12;
/// Кадров после смены режима: сцена пересобирается целиком.
const WARMUP_MODE: u32 = 60;
/// Кадров замера с каждой точки.
const MEASURE: u32 = 40;

/// Камера у подставки `station` с точки `view`.
pub fn camera(station: usize, view: usize) -> Camera3D {
    let (_, az, el, share) = VIEWS[view];
    let (az, el) = (az.to_radians(), el.to_radians());
    let target = Vec3::new(station as f32 * STATION_STEP, BOX_MIDDLE_Y, 0.0);
    let dir = Vec3::new(el.cos() * az.sin(), el.sin(), el.cos() * az.cos());
    Camera3D::looking_at(target + dir * DISTANCE * share, target)
}

/// Средние за точку: весь кадр и реймарчинг, мс.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Sample {
    frame: f64,
    march: f64,
}

/// Что делать после кадра.
#[derive(Debug, PartialEq)]
pub enum Step {
    Continue,
    /// Поставить режим и камеру (режим мог не поменяться).
    Set(Mode, Camera3D),
    /// Готово: отчёт.
    Done(String),
}

/// Идущий замер.
pub struct IsoclayBench {
    mode: usize,
    station: usize,
    view: usize,
    frames: u32,
    warmup: u32,
    sum: Sample,
    counted: u32,
    /// [режим][подставка][точка].
    results: Vec<Vec<Vec<Option<Sample>>>>,
}

impl IsoclayBench {
    /// Начать; первый режим и камера — [`IsoclayBench::first`].
    pub fn new() -> Self {
        IsoclayBench {
            mode: 0,
            station: 0,
            view: 0,
            frames: 0,
            warmup: WARMUP_MODE,
            sum: Sample::default(),
            counted: 0,
            results: vec![vec![vec![None; VIEWS.len()]; MODELS.len()]; MODES.len()],
        }
    }

    pub fn first() -> (Mode, Camera3D) {
        (MODES[0], camera(0, 0))
    }

    /// Строка для панели.
    pub fn status(&self) -> String {
        let done = (self.mode * MODELS.len() + self.station) * VIEWS.len() + self.view;
        let total = MODES.len() * MODELS.len() * VIEWS.len();
        format!(
            "Замер IsoClay: {} из {total} ({}, {}, {}), не трогайте камеру",
            done + 1,
            MODES[self.mode].label,
            MODELS[self.station],
            VIEWS[self.view].0
        )
    }

    /// Режим замера сейчас.
    pub fn mode(&self) -> Mode {
        MODES[self.mode]
    }

    /// Кадр не годится для замера (сетки «треугольников» ещё строятся): разгон заново.
    pub fn hold(&mut self) {
        self.frames = 0;
        self.sum = Sample::default();
        self.counted = 0;
    }

    /// Учитывает кадр.
    pub fn add(&mut self, timings: Option<&GpuFrameTimings>) -> Step {
        self.frames += 1;
        if self.frames > self.warmup
            && let Some(t) = timings
        {
            let march = t
                .passes
                .iter()
                .filter(|p| p.name == "реймарчинг")
                .map(|p| p.ms)
                .sum::<f64>();
            self.sum.frame += t.total_ms;
            self.sum.march += march;
            self.counted += 1;
        }
        if self.frames < self.warmup + MEASURE {
            return Step::Continue;
        }
        let n = f64::from(self.counted.max(1));
        self.results[self.mode][self.station][self.view] = (self.counted > 0).then(|| Sample {
            frame: self.sum.frame / n,
            march: self.sum.march / n,
        });
        self.sum = Sample::default();
        self.counted = 0;
        self.frames = 0;
        self.warmup = WARMUP;
        self.view += 1;
        if self.view == VIEWS.len() {
            self.view = 0;
            self.station += 1;
        }
        if self.station == MODELS.len() {
            self.station = 0;
            self.mode += 1;
            self.warmup = WARMUP_MODE;
        }
        if self.mode == MODES.len() {
            return Step::Done(self.report());
        }
        Step::Set(MODES[self.mode], camera(self.station, self.view))
    }

    /// Таблица: строка на модель, столбцы — режимы; в клетке среднее по четырём точкам и
    /// худшая точка (весь кадр видеокарты, мс), для режима «сейчас» ещё реймарчинг.
    fn report(&self) -> String {
        let mut out = String::from(
            "Замер IsoClay (С.0): весь кадр видеокарты, мс — среднее по 4 точкам / худшая точка\n",
        );
        out.push_str("| Модель | сейчас | реймарчинг сейчас |");
        for m in &MODES[1..] {
            out.push_str(&format!(" {} |", m.label));
        }
        out.push_str("\n|---|---|---|");
        for _ in &MODES[1..] {
            out.push_str("---|");
        }
        for (s, name) in MODELS.iter().enumerate() {
            out.push_str(&format!("\n| {name} |"));
            for (m, _) in MODES.iter().enumerate() {
                let samples: Vec<Sample> = self.results[m][s].iter().flatten().copied().collect();
                let cell = if samples.is_empty() {
                    "нет замера".to_string()
                } else {
                    let n = samples.len() as f64;
                    let mean = samples.iter().map(|x| x.frame).sum::<f64>() / n;
                    let worst = samples.iter().map(|x| x.frame).fold(0.0, f64::max);
                    format!("{mean:.2} / {worst:.2}")
                };
                out.push_str(&format!(" {cell} |"));
                if m == 0 {
                    let march = if samples.is_empty() {
                        "нет замера".to_string()
                    } else {
                        let n = samples.len() as f64;
                        format!("{:.2}", samples.iter().map(|x| x.march).sum::<f64>() / n)
                    };
                    out.push_str(&format!(" {march} |"));
                }
            }
        }
        out.push_str(
            "\nМодели на 1 024 и 4 096 правок в режиме «без деталей-предметов» не собираются \
             (больше 16 384 слов программы): там пустая подставка.\n",
        );
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use reyvec_app::PassTiming;

    fn frame(ms: f64) -> GpuFrameTimings {
        GpuFrameTimings {
            total_ms: ms,
            passes: vec![PassTiming {
                name: "реймарчинг",
                ms: ms / 2.0,
            }],
        }
    }

    #[test]
    fn walks_every_mode_station_and_view_then_reports() {
        let mut bench = IsoclayBench::new();
        let mut sets = 0;
        let mut report = None;
        for _ in 0..1_000_000 {
            // Время кадра растёт с номером подставки: 1 мс у первой, 15 у последней.
            let t = frame(bench.station as f64 + 1.0);
            match bench.add(Some(&t)) {
                Step::Continue => {}
                Step::Set(..) => sets += 1,
                Step::Done(text) => {
                    report = Some(text);
                    break;
                }
            }
        }
        let report = report.expect("замер кончается");
        assert_eq!(sets, MODES.len() * MODELS.len() * VIEWS.len() - 1);
        assert!(
            report.contains("| бочка | 1.00 / 1.00 | 0.50 |"),
            "{report}"
        );
        assert!(
            report.contains("| нагрузка-4096-гранёная | 15.00 / 15.00 | 7.50 |"),
            "{report}"
        );
    }

    #[test]
    fn hold_restarts_the_warmup() {
        let mut bench = IsoclayBench::new();
        for _ in 0..WARMUP_MODE + MEASURE - 1 {
            assert_eq!(bench.add(Some(&frame(100.0))), Step::Continue);
        }
        bench.hold();
        let mut steps = 0;
        loop {
            steps += 1;
            if let Step::Set(..) = bench.add(Some(&frame(1.0))) {
                break;
            }
        }
        assert_eq!(steps, WARMUP_MODE + MEASURE);
    }

    #[test]
    fn no_timings_means_no_measurement_not_zero() {
        let mut bench = IsoclayBench::new();
        let report = loop {
            if let Step::Done(text) = bench.add(None) {
                break text;
            }
        };
        assert!(report.contains("| бочка | нет замера |"), "{report}");
    }

    #[test]
    fn cameras_look_at_their_stand_from_above_the_floor() {
        for s in 0..MODELS.len() {
            for v in 0..VIEWS.len() {
                let c = camera(s, v);
                assert!(c.eye.y > 0.5, "подставка {s}, точка {v}: {}", c.eye);
                let target = Vec3::new(s as f32 * STATION_STEP, BOX_MIDDLE_Y, 0.0);
                let to = (target - c.eye).normalize();
                assert!(c.forward().dot(to) > 0.999, "камера смотрит мимо");
                // Соседняя подставка дальше, чем своя.
                assert!((c.eye - target).length() < STATION_STEP / 2.0);
            }
        }
    }

    #[test]
    fn stations_match_the_scene_file() {
        let scene = include_str!("../../../scenes/3d/modeller-bench.rspace");
        let mut from = 0;
        for name in MODELS {
            let key = format!("shape: Use(model: \"bench/{name}\")");
            let at = scene[from..]
                .find(&key)
                .unwrap_or_else(|| panic!("{name}: нет в сцене или не по порядку"));
            from += at + key.len();
        }
        assert!(scene.contains(&format!("через {STATION_STEP:.0} м")));
    }
}
