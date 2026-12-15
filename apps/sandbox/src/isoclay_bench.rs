//! Замер стенда IsoClay (этап С.0, `docs/roadmap/isoclay.md`): сцена
//! `scenes/3d/modeller-bench.rspace`, по модели на подставке. Камера по очереди встаёт у
//! каждой подставки с четырёх точек, в каждом из четырёх режимов рисования, и средние
//! времена видеокарты складываются в таблицу. Запуск: `tools\zamer-isoclay.bat` (или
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
    /// Пересчёт запечённого поля у модели каждый кадр (С.0г): время прохода «поле» на
    /// кубик 8³.
    pub field: bool,
    /// Модели кирпичами со своими списками правок (С.0ж).
    pub bricks: bool,
}

pub const MODES: [Mode; 6] = [
    Mode {
        label: "сейчас",
        part_bounds: true,
        split_parts: true,
        triangles: false,
        field: false,
        bricks: false,
    },
    Mode {
        label: "без границ частей",
        part_bounds: false,
        split_parts: true,
        triangles: false,
        field: false,
        bricks: false,
    },
    Mode {
        label: "без деталей-предметов",
        part_bounds: true,
        split_parts: false,
        triangles: false,
        field: false,
        bricks: false,
    },
    Mode {
        label: "треугольники",
        part_bounds: true,
        split_parts: true,
        triangles: true,
        field: false,
        bricks: false,
    },
    Mode {
        label: "кирпичи",
        part_bounds: true,
        split_parts: true,
        triangles: false,
        field: false,
        bricks: true,
    },
    Mode {
        label: "пересчёт поля",
        part_bounds: true,
        split_parts: true,
        triangles: false,
        field: true,
        bricks: false,
    },
];

/// Радиус шара пересчёта поля вокруг модели: коробка 2×2×2 м целиком.
pub const FIELD_STRESS_RADIUS: f32 = 1.8;

/// Кадров после перестановки камеры, которые не считаются (замеры видеокарты приходят с
/// опозданием на кадры в полёте).
const WARMUP: u32 = 12;
/// Кадров после смены режима: сцена пересобирается целиком.
const WARMUP_MODE: u32 = 60;
/// Кадров замера с каждой точки.
const MEASURE: u32 = 40;
/// На медленной видеокарте кадры ждутся не дольше, чем столько секунд: разгон после
/// перестановки камеры, после смены режима и сам замер. Иначе 300 точек замера идут
/// час и больше. Кадров при этом не меньше [`MIN_WARMUP`] и [`MIN_MEASURE`].
const WARMUP_SECONDS: f64 = 0.5;
const WARMUP_MODE_SECONDS: f64 = 2.0;
const MEASURE_SECONDS: f64 = 1.0;
/// Кадров разгона хотя бы столько: замеры видеокарты опаздывают на кадры в полёте.
const MIN_WARMUP: u32 = 4;
const MIN_MEASURE: u32 = 3;

/// Середина коробки модели на подставке `station`.
pub fn station_center(station: usize) -> Vec3 {
    Vec3::new(station as f32 * STATION_STEP, BOX_MIDDLE_Y, 0.0)
}

/// Камера у подставки `station` с точки `view`.
pub fn camera(station: usize, view: usize) -> Camera3D {
    let (_, az, el, share) = VIEWS[view];
    let (az, el) = (az.to_radians(), el.to_radians());
    let target = station_center(station);
    let dir = Vec3::new(el.cos() * az.sin(), el.sin(), el.cos() * az.cos());
    Camera3D::looking_at(target + dir * DISTANCE * share, target)
}

/// Средние за точку: весь кадр и реймарчинг, мс.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Sample {
    frame: f64,
    march: f64,
    /// Проход «поле», мс, копирование кубиков в слои («поле: в слои»), мс, и кубиков за
    /// кадр: всего и с формами рядом.
    field: f64,
    field_copy: f64,
    bricks: f64,
    busy: f64,
}

/// Что делать после кадра.
#[derive(Debug, PartialEq)]
pub enum Step {
    Continue,
    /// Поставить режим и камеру у подставки (режим мог не поменяться).
    Set(Mode, usize, Camera3D),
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
    /// Секунды разгона на этой точке (меньше после перестановки камеры, больше после
    /// смены режима).
    warmup_seconds: f64,
    /// Когда начался разгон и когда замер на этой точке (секунды часов [`Self::add`]).
    started: Option<f64>,
    measuring: Option<f64>,
    /// Кадров замера на этой точке (и без времён видеокарты).
    measured: u32,
    sum: Sample,
    counted: u32,
    /// [режим][подставка][точка].
    results: Vec<Vec<Vec<Option<Sample>>>>,
    /// Проходы видеокарты по режимам (С.0е): имя, сумма мс за учтённые кадры; имена в
    /// порядке выполнения. Последний — «пустая подставка» (см. [`empty_stand`]).
    passes: Vec<PassSums>,
}

/// Суммы проходов за кадры одного режима.
#[derive(Clone, Debug, Default)]
struct PassSums {
    frames: u32,
    ms: Vec<(&'static str, f64)>,
}

impl PassSums {
    fn add(&mut self, t: &GpuFrameTimings) {
        self.frames += 1;
        for p in &t.passes {
            match self.ms.iter_mut().find(|(name, _)| *name == p.name) {
                Some((_, sum)) => *sum += p.ms,
                None => self.ms.push((p.name, p.ms)),
            }
        }
    }

    fn mean(&self, name: &str) -> Option<f64> {
        let (_, sum) = self.ms.iter().find(|(n, _)| *n == name)?;
        Some(sum / f64::from(self.frames.max(1)))
    }
}

/// Подставка пустая: модели 1 024 и 4 096 правок без деталей-предметов не собираются (больше
/// 16 384 слов) — кадр стоит столько, сколько сама сцена стенда.
fn empty_stand(mode: usize, station: usize) -> bool {
    !MODES[mode].split_parts && station >= MODELS.len() - 4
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
            warmup_seconds: WARMUP_MODE_SECONDS,
            started: None,
            measuring: None,
            measured: 0,
            sum: Sample::default(),
            counted: 0,
            results: vec![vec![vec![None; VIEWS.len()]; MODELS.len()]; MODES.len()],
            passes: vec![PassSums::default(); MODES.len() + 1],
        }
    }

    pub fn first() -> (Mode, usize, Camera3D) {
        (MODES[0], 0, camera(0, 0))
    }

    /// Точек замера готово и всего.
    fn progress(&self) -> (usize, usize) {
        let done = (self.mode * MODELS.len() + self.station) * VIEWS.len() + self.view;
        (done, MODES.len() * MODELS.len() * VIEWS.len())
    }

    /// Строка для панели.
    pub fn status(&self) -> String {
        let (done, total) = self.progress();
        format!(
            "Замер IsoClay: {} из {total} ({}, {}, {}), не трогайте камеру",
            done + 1,
            MODES[self.mode].label,
            MODELS[self.station],
            VIEWS[self.view].0
        )
    }

    /// Подставка, у которой камера сейчас.
    pub fn station(&self) -> usize {
        self.station
    }

    /// Режим замера сейчас.
    pub fn mode(&self) -> Mode {
        MODES[self.mode]
    }

    /// Кадр не годится для замера (сетки «треугольников» ещё строятся): разгон заново.
    pub fn hold(&mut self) {
        self.frames = 0;
        self.started = None;
        self.measuring = None;
        self.measured = 0;
        self.sum = Sample::default();
        self.counted = 0;
    }

    /// Учитывает кадр; `bricks` — кубиков поля за кадр, всего и с формами рядом; `now` —
    /// секунды по любым часам, которые идут вперёд (разгон и замер на медленной
    /// видеокарте ограничены по времени).
    pub fn add(
        &mut self,
        timings: Option<&GpuFrameTimings>,
        bricks: (usize, usize),
        now: f64,
    ) -> Step {
        self.frames += 1;
        let started = *self.started.get_or_insert(now);
        if self.measuring.is_none()
            && (self.frames > self.warmup
                || (self.frames > MIN_WARMUP && now - started >= self.warmup_seconds))
        {
            self.measuring = Some(now);
        }
        let Some(measuring) = self.measuring else {
            return Step::Continue;
        };
        self.measured += 1;
        if let Some(t) = timings {
            let pass = |name: &str| {
                t.passes
                    .iter()
                    .filter(|p| p.name == name)
                    .map(|p| p.ms)
                    .sum::<f64>()
            };
            self.sum.frame += t.total_ms;
            self.sum.march += pass("реймарчинг");
            self.sum.field += pass("поле");
            self.sum.field_copy += pass("поле: в слои");
            self.passes[self.mode].add(t);
            if empty_stand(self.mode, self.station) {
                self.passes[MODES.len()].add(t);
            }
            self.sum.bricks += bricks.0 as f64;
            self.sum.busy += bricks.1 as f64;
            self.counted += 1;
        }
        let enough = self.measured >= MEASURE
            || (self.measured >= MIN_MEASURE && now - measuring >= MEASURE_SECONDS);
        if !enough {
            return Step::Continue;
        }
        let n = f64::from(self.counted.max(1));
        self.results[self.mode][self.station][self.view] = (self.counted > 0).then(|| Sample {
            frame: self.sum.frame / n,
            march: self.sum.march / n,
            field: self.sum.field / n,
            field_copy: self.sum.field_copy / n,
            bricks: self.sum.bricks / n,
            busy: self.sum.busy / n,
        });
        self.hold();
        self.warmup = WARMUP;
        self.warmup_seconds = WARMUP_SECONDS;
        self.view += 1;
        if self.view == VIEWS.len() {
            self.view = 0;
            self.station += 1;
        }
        if self.station == MODELS.len() {
            self.station = 0;
            self.mode += 1;
            self.warmup = WARMUP_MODE;
            self.warmup_seconds = WARMUP_MODE_SECONDS;
        }
        if self.mode == MODES.len() {
            return Step::Done(self.report());
        }
        Step::Set(
            MODES[self.mode],
            self.station,
            camera(self.station, self.view),
        )
    }

    /// Отчёт о том, что успели: та же таблица, недомеренные клетки — «нет замера», и
    /// строка о том, сколько точек сделано. Пишется в файл по ходу замера, чтобы окно,
    /// закрытое раньше конца, не уносило всё.
    pub fn report_so_far(&self) -> String {
        let (done, total) = self.progress();
        format!(
            "{}Замер не закончен: сделано {done} из {total} точек.\n",
            self.report()
        )
    }

    /// Проходы видеокарты (С.0е): строка на проход в порядке выполнения, столбцы — режимы
    /// (среднее по всем точкам режима) и пустая подставка; мс на кадр.
    fn passes_table(&self) -> String {
        let mut names: Vec<&'static str> = Vec::new();
        for sums in &self.passes {
            for (name, _) in &sums.ms {
                if !names.contains(name) {
                    names.push(name);
                }
            }
        }
        if names.is_empty() {
            return String::new();
        }
        let mut out = String::from(
            "\n\nПроходы видеокарты, мс на кадр — среднее по всем точкам режима; «пустая \
             подставка» — модели 1 024 и 4 096 правок без деталей-предметов (сцена без модели):\n\
             | Проход |",
        );
        for m in &MODES {
            out.push_str(&format!(" {} |", m.label));
        }
        out.push_str(" пустая подставка |\n|---|");
        for _ in 0..=MODES.len() {
            out.push_str("---|");
        }
        let cell = |sums: &PassSums, name: &str| match sums.mean(name) {
            Some(ms) if sums.frames > 0 => format!("{ms:.3}"),
            _ => "—".into(),
        };
        for name in names {
            out.push_str(&format!("\n| {name} |"));
            for sums in &self.passes {
                out.push_str(&format!(" {} |", cell(sums, name)));
            }
        }
        out
    }

    /// Таблица: строка на модель, столбцы — режимы; в клетке среднее по четырём точкам и
    /// худшая точка (весь кадр видеокарты, мс), для режимов «сейчас» и «кирпичи» ещё
    /// реймарчинг.
    fn report(&self) -> String {
        let mut out = String::from(
            "Замер IsoClay (С.0): весь кадр видеокарты, мс — среднее по 4 точкам / худшая точка\n",
        );
        let draw = MODES.iter().filter(|m| !m.field).count();
        out.push_str("| Модель | сейчас | реймарчинг сейчас |");
        for m in &MODES[1..draw] {
            out.push_str(&format!(" {} |", m.label));
            if m.bricks {
                out.push_str(" реймарчинг кирпичи |");
            }
        }
        out.push_str("\n|---|---|---|");
        for m in &MODES[1..draw] {
            out.push_str(if m.bricks { "---|---|" } else { "---|" });
        }
        for (s, name) in MODELS.iter().enumerate() {
            out.push_str(&format!("\n| {name} |"));
            for (m, mode) in MODES.iter().enumerate().take(draw) {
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
                if m == 0 || mode.bricks {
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
        if let Some(m) = MODES.iter().position(|m| m.field) {
            out.push_str(
                "\n\nПересчёт запечённого поля у модели каждый кадр (кубик 8×8×8 точек), \
                 среднее по 4 точкам:\n\
                 | Модель | кубиков за кадр | из них с формами | проход «поле», мс | мкс на кубик с формами | «поле: в слои», мс |\n\
                 |---|---|---|---|---|---|",
            );
            for (s, name) in MODELS.iter().enumerate() {
                let samples: Vec<Sample> = self.results[m][s].iter().flatten().copied().collect();
                if samples.is_empty() {
                    out.push_str(&format!("\n| {name} | нет замера | | | | |"));
                    continue;
                }
                let n = samples.len() as f64;
                let mean = |f: fn(&Sample) -> f64| samples.iter().map(f).sum::<f64>() / n;
                let (bricks, busy, field, copy) = (
                    mean(|x| x.bricks),
                    mean(|x| x.busy),
                    mean(|x| x.field),
                    mean(|x| x.field_copy),
                );
                let per = if busy > 0.0 {
                    format!("{:.2}", field * 1000.0 / busy)
                } else {
                    "—".into()
                };
                out.push_str(&format!(
                    "\n| {name} | {bricks:.0} | {busy:.0} | {field:.3} | {per} | {copy:.3} |"
                ));
            }
        }
        out.push_str(&self.passes_table());
        out.push_str(
            "\n\nМодели на 1 024 и 4 096 правок в режиме «без деталей-предметов» не собираются \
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
            passes: vec![
                PassTiming {
                    name: "реймарчинг",
                    ms: ms / 2.0,
                },
                PassTiming {
                    name: "поле",
                    ms: ms / 10.0,
                },
            ],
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
            match bench.add(Some(&t), (10, 4), 0.0) {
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
        // Поле: 0,1 мс на 4 кубика с формами — 25 мкс на кубик; копирования в кадре нет.
        assert!(
            report.contains("| бочка | 10 | 4 | 0.100 | 25.00 | 0.000 |"),
            "{report}"
        );
        // Проходы: «реймарчинг» — половина кадра; пустая подставка — подставки 12–15
        // (кадр 12…15 мс), в среднем 13,5 мс, реймарчинг 6,75.
        assert!(report.contains("| Проход | сейчас |"), "{report}");
        assert!(
            report
                .contains("| реймарчинг | 4.000 | 4.000 | 4.000 | 4.000 | 4.000 | 4.000 | 6.750 |"),
            "{report}"
        );
    }

    #[test]
    fn hold_restarts_the_warmup() {
        let mut bench = IsoclayBench::new();
        for _ in 0..WARMUP_MODE + MEASURE - 1 {
            assert_eq!(bench.add(Some(&frame(100.0)), (0, 0), 0.0), Step::Continue);
        }
        bench.hold();
        let mut steps = 0;
        loop {
            steps += 1;
            if let Step::Set(..) = bench.add(Some(&frame(1.0)), (0, 0), 0.0) {
                break;
            }
        }
        assert_eq!(steps, WARMUP_MODE + MEASURE);
    }

    #[test]
    fn slow_card_finishes_in_minutes_not_hours() {
        // Видеокарта рисует кадр полсекунды: по кадрам замер шёл бы 300 × 52 кадра.
        let mut bench = IsoclayBench::new();
        let mut now = 0.0;
        let report = loop {
            now += 0.5;
            if let Step::Done(text) = bench.add(Some(&frame(500.0)), (0, 0), now) {
                break text;
            }
        };
        assert!(now < 60.0 * 60.0, "замер шёл {now} с");
        assert!(report.contains("| бочка | 500.00 / 500.00 |"), "{report}");
        // Быстрая видеокарта по-прежнему меряет по 40 кадров с точки.
        const { assert!(MIN_MEASURE < MEASURE && MIN_WARMUP < WARMUP) };
    }

    #[test]
    fn report_so_far_says_how_much_is_done() {
        let mut bench = IsoclayBench::new();
        while bench.station < 2 {
            bench.add(Some(&frame(2.0)), (0, 0), 0.0);
        }
        let text = bench.report_so_far();
        assert!(text.contains("| бочка | 2.00 / 2.00 | 1.00 |"), "{text}");
        assert!(text.contains("| здание | нет замера |"), "{text}");
        assert!(text.contains("сделано 8 из 360 точек"), "{text}");
    }

    #[test]
    fn no_timings_means_no_measurement_not_zero() {
        let mut bench = IsoclayBench::new();
        let report = loop {
            if let Step::Done(text) = bench.add(None, (0, 0), 0.0) {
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
