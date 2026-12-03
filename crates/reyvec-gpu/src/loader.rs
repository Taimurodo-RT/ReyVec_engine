//! Загрузка в фоне для графики (этап 5.4; с шага Д.3в — своя у графики, файл сцены
//! мир игры грузит сам).
//!
//! Тяжёлая часть любой загрузки — разбор файла и нарезка кривых на треугольники. Ей не
//! нужен ни набор фигур, ни видеокарта, поэтому она идёт в своём потоке «загрузка»:
//! поток кадра отдаёт задание ([`Loader::submit`]) и рисует дальше, а когда задание
//! готово, забирает результат ([`Loader::poll`]) и только кладёт готовые треугольники в
//! набор (`ShapeLibrary::append`, `insert_detail`). Это копирование, а не нарезка: оно в
//! сотни раз быстрее.
//!
//! Задания идут по одному и по порядку. Набор фигур остаётся в потоке кадра, поэтому
//! никаких замков вокруг него нет: в фон уходят копии (текст файла, байты рисунка, копия
//! фигуры для уровня детализации), назад приходят готовые пачки. Поле уровня 2.5D-вида
//! (7.18в) считается здесь же, само по себе — несколькими потоками.

use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use reyvec_sdf::layer_bake::{BakeStats, LayerBake};
use reyvec_sdf::layer_field::LayerField;
use reyvec_svg::{SvgDrawing, SvgOptions, load_svg};
use reyvec_vector::{DetailJob, PreparedDetail, ShapeBatch, ShapeTrash, Tessellator};

/// Что загрузить.
pub enum LoadJob {
    /// Рисунок SVG.
    Svg {
        data: Arc<[u8]>,
        options: SvgOptions,
    },
    /// Уровни детализации (`ShapeLibrary::detail_job`).
    Details(Vec<DetailJob>),
    /// Память удалённых фигур (5.5б): освободить здесь, а не в кадре.
    Discard(ShapeTrash),
    /// Поле уровня 2.5D-вида (7.18в): неподвижные фигуры и твёрдое в одно поле.
    /// `ticket` — номер запроса у того, кто просил (вернётся с результатом).
    LevelField { ticket: u64, bake: Box<LayerBake> },
}

/// Что получилось.
pub enum LoadResult {
    /// Рисунок и его фигуры. Номера фигур в рисунке — номера в пачке: после
    /// `ShapeLibrary::append` их сдвигают через `SvgDrawing::offset_shapes`.
    Svg {
        result: Result<(SvgDrawing, ShapeBatch), String>,
    },
    /// Готовые уровни (не получившиеся пропущены и записаны в журнал).
    Details(Vec<PreparedDetail>),
    /// Удалённые фигуры освобождены.
    Discarded,
    /// Запечённое поле уровня по запросу `ticket`; `None` — фигур нет или запекание
    /// отменено.
    LevelField {
        ticket: u64,
        result: Option<Box<(LayerField, BakeStats)>>,
    },
}

/// Готовое задание.
pub struct Loaded {
    /// Номер задания (его вернул [`Loader::submit`]).
    pub job: u64,
    pub result: LoadResult,
    /// Сколько задание делалось в фоне.
    pub took: Duration,
}

/// Поток загрузки.
pub struct Loader {
    jobs: Option<Sender<(u64, LoadJob)>>,
    done: Receiver<Loaded>,
    thread: Option<JoinHandle<()>>,
    next: u64,
    pending: usize,
}

impl Loader {
    /// Запускает поток загрузки. Фигуры режутся разбиением `tessellator`
    /// (`ShapeLibrary::tessellator` того набора, куда их потом положат).
    pub fn start(tessellator: Tessellator) -> Self {
        let (jobs, inbox) = channel::<(u64, LoadJob)>();
        let (outbox, done) = channel();
        let thread = std::thread::Builder::new()
            .name("загрузка".into())
            .spawn(move || {
                for (job, what) in inbox {
                    let started = Instant::now();
                    let result = run(what, tessellator);
                    let loaded = Loaded {
                        job,
                        result,
                        took: started.elapsed(),
                    };
                    if outbox.send(loaded).is_err() {
                        break;
                    }
                }
            })
            .expect("поток загрузки");
        Self {
            jobs: Some(jobs),
            done,
            thread: Some(thread),
            next: 0,
            pending: 0,
        }
    }

    /// Отдаёт задание в фон и сразу возвращает его номер.
    pub fn submit(&mut self, job: LoadJob) -> u64 {
        self.next += 1;
        if let Some(jobs) = &self.jobs
            && jobs.send((self.next, job)).is_ok()
        {
            self.pending += 1;
        }
        self.next
    }

    /// Готовое задание, если есть (не ждёт).
    pub fn poll(&mut self) -> Option<Loaded> {
        let loaded = self.done.try_recv().ok()?;
        self.pending -= 1;
        Some(loaded)
    }

    #[cfg(test)]
    /// Ждёт следующее готовое задание (для тестов и картинок без окна). `None`, если
    /// заданий в работе нет.
    pub fn wait(&mut self) -> Option<Loaded> {
        if self.pending == 0 {
            return None;
        }
        let loaded = self.done.recv().ok()?;
        self.pending -= 1;
        Some(loaded)
    }

    /// Сколько заданий в работе.
    pub fn pending(&self) -> usize {
        self.pending
    }
}

impl Drop for Loader {
    fn drop(&mut self) {
        // Без отправителя очередь заданий кончается, и поток выходит после текущего.
        self.jobs = None;
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

fn run(job: LoadJob, tessellator: Tessellator) -> LoadResult {
    match job {
        LoadJob::Svg { data, options } => {
            let mut batch = ShapeBatch::new(tessellator);
            let result = load_svg(&data, &mut batch, options)
                .map(|d| (d, batch))
                .map_err(|e| e.to_string());
            LoadResult::Svg { result }
        }
        LoadJob::Discard(trash) => {
            drop(trash);
            LoadResult::Discarded
        }
        LoadJob::LevelField { ticket, bake } => LoadResult::LevelField {
            ticket,
            result: bake.run().map(Box::new),
        },
        LoadJob::Details(jobs) => LoadResult::Details(
            jobs.into_iter()
                .filter_map(|job| {
                    let (id, level) = (job.id(), job.level());
                    job.run()
                        .map_err(|e| {
                            tracing::warn!("уровень детализации {level} фигуры {}: {e}", id.0);
                        })
                        .ok()
                })
                .collect(),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kurbo::Shape as _;
    use reyvec_vector::{Color, SceneItem, Shape, ShapeId, ShapeLibrary};

    fn library() -> ShapeLibrary {
        ShapeLibrary::new(0.0005)
    }

    #[test]
    fn loader_cuts_in_background_and_frame_only_appends() {
        use reyvec_vector::DETAIL_FINEST;
        let mut lib = library();
        // Что-то уже лежит в наборе: номера пачки должны сдвинуться.
        let circle = kurbo::Circle::new((0.0, 0.0), 0.3).to_path(1e-3);
        let base = lib.add(Shape::fill(circle, Color::WHITE)).unwrap();
        let mut loader = Loader::start(lib.tessellator());
        let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10">
            <rect width="10" height="10" fill="#f00"/><circle cx="5" cy="5" r="3" fill="#0f0"/></svg>"##;
        loader.submit(LoadJob::Svg {
            data: svg.as_slice().into(),
            options: reyvec_svg::SvgOptions::default(),
        });
        loader.submit(LoadJob::Details(vec![
            lib.detail_job(base, DETAIL_FINEST).unwrap(),
        ]));
        // Память удалённой фигуры освобождается в фоне.
        lib.defer_drops(true);
        let gone = lib
            .add(Shape::fill(
                kurbo::Rect::new(0.0, 0.0, 1.0, 1.0).to_path(1e-3),
                Color::WHITE,
            ))
            .unwrap();
        lib.remove(gone);
        loader.submit(LoadJob::Discard(lib.take_trash()));
        assert!(lib.take_trash().is_empty());
        // Поле уровня (7.18в) считается тут же, со своим номером запроса.
        use reyvec_sdf::layer_bake::{Flat2, LayerBake, Placed2};
        loader.submit(LoadJob::LevelField {
            ticket: 7,
            bake: Box::new(LayerBake {
                cell: 0.05,
                band: 0.5,
                first: vec![Placed2 {
                    flat: Flat2::Rect {
                        center: glam::Vec2::ZERO,
                        half: glam::Vec2::ONE,
                    },
                    at: glam::Vec2::ZERO,
                    angle: 0.0,
                    scale: 1.0,
                    mirror: false,
                    material: 0,
                }],
                second: Vec::new(),
                second_layer: None,
                threads: 2,
                cancel: Default::default(),
            }),
        });
        assert_eq!(loader.pending(), 4);
        let mut kinds = Vec::new();
        while let Some(done) = loader.wait() {
            match done.result {
                LoadResult::Svg { result, .. } => {
                    let (mut drawing, batch) = result.unwrap();
                    assert_eq!(batch.len(), 2);
                    let first = lib.append(batch);
                    drawing.offset_shapes(first);
                    let ids: Vec<u32> = drawing
                        .items
                        .iter()
                        .filter_map(|i| match i {
                            SceneItem::Shape(s) => Some(s.shape.0),
                            _ => None,
                        })
                        .collect();
                    assert_eq!(ids, [first, first + 1]);
                    assert!(lib.mesh(ShapeId(first + 1)).unwrap().triangle_count() > 0);
                    kinds.push("svg");
                }
                LoadResult::Details(details) => {
                    assert_eq!(details.len(), 1);
                    for d in details {
                        let id = lib.insert_detail(d);
                        assert_eq!(lib.detail(base, DETAIL_FINEST), id);
                    }
                    kinds.push("details");
                }
                LoadResult::Discarded => {
                    kinds.push("discard");
                }
                LoadResult::LevelField { ticket, result } => {
                    assert_eq!(ticket, 7);
                    let (field, stats) = *result.expect("поле уровня");
                    assert_eq!(stats.points, (field.size().0 * field.size().1) as usize);
                    kinds.push("field");
                }
            }
        }
        // По порядку заданий.
        assert_eq!(kinds, ["svg", "details", "discard", "field"]);
        assert_eq!(loader.pending(), 0);
        assert!(loader.poll().is_none());
    }
}
