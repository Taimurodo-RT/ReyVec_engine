//! Кирпичи со своими списками правок (скорость SDF, `docs/roadmap/isoclay.md`, С.0ж):
//! эталон на процессоре.
//!
//! Сегодня каждый шаг луча у модели считает всю её программу: бочка из 20 правок стоит
//! 1,4 мс на весь экран, модель из 1 024 правок — 9 мс. Но у любой точки модели рядом
//! лишь несколько правок, остальные далеко и в расстоянии у поверхности ничего не меняют.
//!
//! Поэтому коробка модели делится на кубики-кирпичи (сторона `side`). Для каждого кирпича
//! дерево формы **обрезается** ([`prune`]): выбрасывается всё, что в этом кирпиче не может
//! изменить расстояние в полосе `±reach`. Обрезанное дерево — это выборка команд из
//! программы всей модели (те же примитивы с теми же матрицами и те же операции, только не
//! все), поэтому у кирпича хранится лишь **список номеров команд**, а сами команды — одни
//! на модель. Одинаковые списки у разных кирпичей — один. Кирпич, где формы ближе
//! `reach` нет вовсе, пустой: в нём хранится, сколько пустых кирпичей до ближайшего
//! непустого, и луч перелетает их одним шагом.
//!
//! Главное свойство: **в полосе `±reach` поле кирпича равно полю всей модели** (с точностью
//! до округления), а за полосой оба поля за ней же. Поэтому поверхность, нормали и швы
//! между кирпичами те же, что у целой программы, а шаг `min(d, reach)` безопасен.
//!
//! Почему обрезка честная. Операции (наименьшее, наибольшее, плавные швы, минус у
//! вырезания) монотонны и не растягивают расстояния. Значение формы в кирпиче не меньше
//! расстояния от её коробки до кирпича. Если форма дальше полосы её операции, то:
//! - жёсткое объединение и вырезание её не замечают, пока итог в полосе;
//! - плавный шов шириной `k` смешивает только значения ближе `k` друг к другу и опускает
//!   итог не больше чем на `k/4`, поэтому полосу для детей плавной операции расширяем на
//!   `1,25 k` — но только если у операции осталось больше одного ребёнка;
//! - пересечение с далёкой формой само далеко.

use std::collections::HashMap;

use glam::{IVec3, Vec3};

use crate::shape3d::{
    CompileError, ESTIMATE_MATERIAL, Edit, EditOp, Program, Shape3, compile_long, rotation,
};

/// Расширение полосы детей плавной операции на ширину шва: шов смешивает значения ближе
/// `k` друг к другу и опускает итог не больше чем на `k / 4`.
const SEAM_REACH: f32 = 1.25;

/// Расстояние между коробками (0, если пересекаются).
fn boxes_distance(a: (Vec3, Vec3), b: (Vec3, Vec3)) -> f32 {
    (b.0 - a.1).max(a.0 - b.1).max(Vec3::ZERO).length()
}

/// Форма дальше `reach` от области `region`: её значение там больше `reach`.
fn far(shape: &Shape3, region: (Vec3, Vec3), reach: f32) -> bool {
    shape
        .bounds_box()
        .is_some_and(|b| boxes_distance(b, region) > reach)
}

/// Коробка точек `points`.
fn box_of(points: impl IntoIterator<Item = Vec3>) -> (Vec3, Vec3) {
    points.into_iter().fold(
        (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN)),
        |(lo, hi), p| (lo.min(p), hi.max(p)),
    )
}

/// Углы коробки.
fn corners((lo, hi): (Vec3, Vec3)) -> impl Iterator<Item = Vec3> {
    (0..8).map(move |i| {
        Vec3::new(
            if i & 1 == 0 { lo.x } else { hi.x },
            if i & 2 == 0 { lo.y } else { hi.y },
            if i & 4 == 0 { lo.z } else { hi.z },
        )
    })
}

/// Обрезать дерево формы для области `region`: выбросить всё, что там не меняет
/// расстояние в полосе `±reach`. `None` — форма в области дальше `reach` целиком.
pub fn prune(shape: &Shape3, region: (Vec3, Vec3), reach: f32) -> Option<Shape3> {
    if far(shape, region, reach) {
        return None;
    }
    match shape {
        Shape3::Union { shapes, smooth } => {
            let wide = reach + SEAM_REACH * smooth.abs();
            let near: Vec<&Shape3> = shapes.iter().filter(|c| !far(c, region, wide)).collect();
            // Один ребёнок — объединение равно ему, шов не участвует.
            let child_reach = if near.len() > 1 { wide } else { reach };
            let mut kept: Vec<Shape3> = near
                .into_iter()
                .filter_map(|c| prune(c, region, child_reach))
                .collect();
            match kept.len() {
                0 => None,
                1 => kept.pop(),
                _ => Some(Shape3::Union {
                    shapes: kept,
                    smooth: *smooth,
                }),
            }
        }
        Shape3::Subtract { base, cut, smooth } => {
            let wide = reach + SEAM_REACH * smooth.abs();
            let near: Vec<&Shape3> = cut.iter().filter(|c| !far(c, region, wide)).collect();
            let child_reach = if near.is_empty() { reach } else { wide };
            let base = prune(base, region, child_reach)?;
            let cut: Vec<Shape3> = near
                .into_iter()
                .filter_map(|c| prune(c, region, child_reach))
                .collect();
            if cut.is_empty() {
                Some(base)
            } else {
                Some(Shape3::Subtract {
                    base: Box::new(base),
                    cut,
                    smooth: *smooth,
                })
            }
        }
        Shape3::Intersect { shapes, smooth } => {
            let wide = reach + SEAM_REACH * smooth.abs();
            let kept: Option<Vec<Shape3>> = shapes.iter().map(|c| prune(c, region, wide)).collect();
            let mut kept = kept?;
            if kept.len() == 1 {
                kept.pop()
            } else {
                Some(Shape3::Intersect {
                    shapes: kept,
                    smooth: *smooth,
                })
            }
        }
        Shape3::Move {
            at,
            turn,
            scale,
            shape: inner,
        } => {
            // Область в осях формы: коробка повёрнутых углов (не меньше настоящей).
            let inv = rotation(*turn).transpose() / *scale;
            let local = box_of(corners(region).map(|p| inv * (p - Vec3::from(*at))));
            prune(inner, local, reach / *scale).map(|s| Shape3::Move {
                at: *at,
                turn: *turn,
                scale: *scale,
                shape: Box::new(s),
            })
        }
        Shape3::Paint {
            material,
            shape: inner,
        } => prune(inner, region, reach).map(|s| Shape3::Paint {
            material: *material,
            shape: Box::new(s),
        }),
        Shape3::Mirror {
            axis,
            smooth,
            shape: inner,
        } => {
            let mirrored = box_of(corners(region).map(|p| axis.reflect(p)));
            let wide = reach + SEAM_REACH * smooth.abs();
            let direct = !far(inner, region, wide);
            let reflected = !far(inner, mirrored, wide);
            match (direct, reflected) {
                // Отражение далеко — зеркало в этой области равно самой форме.
                (true, false) => prune(inner, region, reach),
                (false, false) => None,
                _ => {
                    let both = (region.0.min(mirrored.0), region.1.max(mirrored.1));
                    let reach = if direct { wide } else { reach };
                    prune(inner, both, reach).map(|s| Shape3::Mirror {
                        axis: *axis,
                        smooth: *smooth,
                        shape: Box::new(s),
                    })
                }
            }
        }
        Shape3::Repeat {
            count,
            step,
            smooth,
            shape: inner,
        } => prune(
            &Shape3::repeat_union(*count, *step, *smooth, inner),
            region,
            reach,
        ),
        Shape3::Stack { edits } => prune_stack(edits, region, reach),
        // Движение и всё остальное — целиком (лист дерева или то, что не делится).
        _ => Some(shape.clone()),
    }
}

/// Обрезка стопки правок. Идём с конца: каждая оставшаяся плавная правка расширяет полосу
/// всего, что было до неё, а выброшенная — нет. Далёкое «оставить общее» делает далёким
/// всё до себя.
fn prune_stack(edits: &[Edit], region: (Vec3, Vec3), reach: f32) -> Option<Shape3> {
    let live: Vec<&Edit> = edits
        .iter()
        .filter(|e| !e.hidden)
        .skip_while(|e| e.op != EditOp::Add)
        .collect();
    // Оставшиеся правки с конца; `cut_off` — всё раньше этой правки далеко.
    let mut kept_rev: Vec<Edit> = Vec::new();
    let mut band = reach;
    for e in live.iter().rev() {
        let wide = band + SEAM_REACH * e.smooth.abs();
        if far(&e.shape, region, wide) {
            if e.op == EditOp::Keep {
                // Общее с далёкой формой далеко: правки до этой ничего не дают.
                break;
            }
            continue;
        }
        let Some(shape) = prune(&e.shape, region, wide) else {
            if e.op == EditOp::Keep {
                break;
            }
            continue;
        };
        let mut kept = (*e).clone();
        kept.shape = shape;
        kept_rev.push(kept);
        band = wide;
    }
    kept_rev.reverse();
    // Правки до первой «добавить» ничего не дают: начало стопки было далеко.
    let start = kept_rev.iter().position(|e| e.op == EditOp::Add)?;
    let mut kept: Vec<Edit> = kept_rev.split_off(start);
    if kept.len() == 1 {
        return kept.pop().map(|e| e.shape);
    }
    kept[0].smooth = 0.0;
    Some(Shape3::Stack { edits: kept })
}

/// Пустой кирпич в [`BrickLists::cells`]: старший бит, в младших — сколько кирпичей до
/// ближайшего непустого по Чебышёву.
pub const EMPTY: u32 = 1 << 31;
/// Больше стольких пустых кирпичей до непустого не считаем: в упаковке на это 15 бит.
pub const MAX_EMPTY_RUN: u32 = 0x7fff;

/// Модель кирпичами со своими списками команд.
#[derive(Clone, Debug)]
pub struct BrickLists {
    /// Угол первого кирпича.
    pub origin: Vec3,
    /// Сторона кирпича.
    pub side: f32,
    /// Кирпичей по осям.
    pub dims: IVec3,
    /// Полоса, в которой поле кирпича равно полю модели.
    pub reach: f32,
    /// На кирпич: номер списка в [`Self::lists`] или [`EMPTY`] с числом пустых до
    /// непустого. X быстрее всего, потом Y, потом Z.
    pub cells: Vec<u32>,
    /// Программа всей модели (без границ частей и без предела длины); в конце — команды
    /// обрезанных деревьев, которые не нашлись в ней выборкой (не бывает, но так честно).
    pub program: Program,
    /// Разные списки команд: номера первых слов команд в [`Self::program`] по порядку.
    pub lists: Vec<Vec<u32>>,
}

/// Команды программы по содержимому: где в ней встречается каждая (по порядку).
struct CommandIndex {
    by_words: HashMap<Vec<u32>, Vec<u32>>,
}

impl CommandIndex {
    fn new(program: &Program) -> Self {
        let starts = program.commands();
        let mut by_words: HashMap<Vec<u32>, Vec<u32>> = HashMap::new();
        for (n, &at) in starts.iter().enumerate() {
            by_words
                .entry(command_words(program, &starts, n).to_vec())
                .or_default()
                .push(at);
        }
        Self { by_words }
    }
}

/// Слова `n`-й команды программы.
fn command_words<'a>(program: &'a Program, starts: &[u32], n: usize) -> &'a [u32] {
    let end = starts
        .get(n + 1)
        .map_or(program.words.len(), |&e| e as usize);
    &program.words[starts[n] as usize..end]
}

impl BrickLists {
    /// Разложить модель на кирпичи стороны `side` с полосой `reach`. Модель с полями слоя
    /// или кирпичами поля так не раскладывается (у них свои картинки по порядку).
    pub fn build(shape: &Shape3, side: f32, reach: f32) -> Result<Self, CompileError> {
        let (lo, hi) = shape
            .bounds_box()
            .unwrap_or((Vec3::splat(-1.0), Vec3::splat(1.0)));
        let pad = Vec3::splat(reach);
        let origin = lo - pad;
        let dims = ((hi + pad - origin) / side)
            .ceil()
            .as_ivec3()
            .max(IVec3::ONE);
        let program = compile_long(shape, false)?;
        let mut out = Self {
            origin,
            side,
            dims,
            reach,
            cells: vec![EMPTY; (dims.x * dims.y * dims.z) as usize],
            program,
            lists: Vec::new(),
        };
        let index = CommandIndex::new(&out.program);
        let mut known: HashMap<Vec<u32>, u32> = HashMap::new();
        // Делим область пополам, пока не дойдём до кирпича: обрезанное дерево области —
        // уже обрезанное для её частей, и далёкая область пуста целиком.
        out.split(shape, IVec3::ZERO, dims, &index, &mut known)?;
        out.fill_empty();
        Ok(out)
    }

    /// Список команд обрезанного дерева: каждая команда — первая такая же в программе
    /// модели после предыдущей. Одинаковые слова выполняются одинаково, поэтому любая
    /// выборка с теми же словами по порядку даёт то же расстояние.
    fn listed(&mut self, tape: &Program, index: &CommandIndex) -> Vec<u32> {
        let starts = tape.commands();
        let mut out = Vec::with_capacity(starts.len());
        let mut after = 0u32;
        let mut found = true;
        for n in 0..starts.len() {
            let words = command_words(tape, &starts, n);
            let at = index.by_words.get(words).and_then(|places| {
                let k = places.partition_point(|&a| a < after);
                places.get(k).copied()
            });
            match at {
                Some(at) => {
                    out.push(at);
                    after = at + 1;
                }
                None => {
                    found = false;
                    break;
                }
            }
        }
        if found {
            return out;
        }
        // Не выборка: команды обрезанного дерева дописываются в конец программы.
        let base = self.program.words.len() as u32;
        self.program.words.extend_from_slice(&tape.words);
        starts.iter().map(|&s| base + s).collect()
    }

    fn split(
        &mut self,
        shape: &Shape3,
        a: IVec3,
        b: IVec3,
        index: &CommandIndex,
        known: &mut HashMap<Vec<u32>, u32>,
    ) -> Result<(), CompileError> {
        let region = (
            self.origin + a.as_vec3() * self.side,
            self.origin + b.as_vec3() * self.side,
        );
        let Some(pruned) = prune(shape, region, self.reach) else {
            return Ok(());
        };
        let size = b - a;
        if size == IVec3::ONE {
            let tape = compile_long(&pruned, false)?;
            let list = self.listed(&tape, index);
            let next = self.lists.len() as u32;
            let n = *known.entry(list.clone()).or_insert(next);
            if n == next {
                self.lists.push(list);
            }
            let i = self.index(a);
            self.cells[i] = n;
            return Ok(());
        }
        // Делим самую длинную сторону.
        let axis = if size.x >= size.y && size.x >= size.z {
            0
        } else if size.y >= size.z {
            1
        } else {
            2
        };
        let mid = a[axis] + size[axis] / 2;
        let (mut b1, mut a2) = (b, a);
        b1[axis] = mid;
        a2[axis] = mid;
        self.split(&pruned, a, b1, index, known)?;
        self.split(&pruned, a2, b, index, known)
    }

    fn index(&self, c: IVec3) -> usize {
        (c.x + self.dims.x * (c.y + self.dims.y * c.z)) as usize
    }

    /// Пустым кирпичам — расстояние по Чебышёву до ближайшего непустого (в кирпичах):
    /// обход в ширину по 26 соседям даёт ровно его.
    fn fill_empty(&mut self) {
        let d = self.dims;
        let mut dist = vec![u32::MAX; self.cells.len()];
        let mut queue = std::collections::VecDeque::new();
        for (i, &c) in self.cells.iter().enumerate() {
            if c & EMPTY == 0 {
                dist[i] = 0;
                queue.push_back(i);
            }
        }
        while let Some(i) = queue.pop_front() {
            let i32_ = i as i32;
            let c = IVec3::new(i32_ % d.x, (i32_ / d.x) % d.y, i32_ / (d.x * d.y));
            for n in 0..27 {
                let off = IVec3::new(n % 3 - 1, (n / 3) % 3 - 1, n / 9 - 1);
                let q = c + off;
                if q.cmplt(IVec3::ZERO).any() || q.cmpge(d).any() {
                    continue;
                }
                let j = self.index(q);
                if dist[j] == u32::MAX {
                    dist[j] = dist[i] + 1;
                    queue.push_back(j);
                }
            }
        }
        for (c, &m) in self.cells.iter_mut().zip(&dist) {
            if *c & EMPTY != 0 {
                // Непустых нет совсем — вся решётка пуста.
                *c = EMPTY | m.min(MAX_EMPTY_RUN);
            }
        }
    }

    /// Номер кирпича точки `p` или `None`, если она вне решётки.
    pub fn cell_at(&self, p: Vec3) -> Option<IVec3> {
        let c = ((p - self.origin) / self.side).floor().as_ivec3();
        (c.cmpge(IVec3::ZERO).all() && c.cmplt(self.dims).all()).then_some(c)
    }

    /// Расстояние в точке и сколько примитивов посчитано. В полосе `±reach` — поле
    /// модели; дальше — нижняя оценка, по которой можно шагать лучом.
    pub fn distance_counted(&self, p: Vec3) -> (f32, usize) {
        let ((d, _), prims) = self.distance_material(p);
        (d, prims)
    }

    /// То же с материалом. Где ответ — только нижняя оценка (пустой кирпич, вне решётки,
    /// расстояние за полосой), материал — [`ESTIMATE_MATERIAL`].
    pub fn distance_material(&self, p: Vec3) -> ((f32, u32), usize) {
        let Some(c) = self.cell_at(p) else {
            let d = outside_grid(self.origin, self.side, self.dims, self.reach, p);
            return ((d, ESTIMATE_MATERIAL), 0);
        };
        let cell = self.cells[self.index(c)];
        if cell & EMPTY != 0 {
            let d = empty_step(cell & !EMPTY, self.side, self.reach);
            return ((d, ESTIMATE_MATERIAL), 0);
        }
        let ((d, m), prims) = self.program.distance_listed(&self.lists[cell as usize], p);
        clamp_band(d, m, self.reach, prims)
    }

    /// Список — цепочка «форма, форма, операция, форма, операция…» (или одна форма).
    fn is_chain(&self, list: &[u32]) -> bool {
        let mut depth = 0;
        for &at in list {
            if self.program.words[at as usize] & 0xff == crate::shape3d::op::PRIM {
                depth += 1;
                if depth > 2 {
                    return false;
                }
            } else {
                depth -= 1;
            }
        }
        true
    }

    /// Слов всего: программа модели и все списки.
    pub fn words(&self) -> usize {
        self.program.words.len() + self.lists.iter().map(Vec::len).sum::<usize>()
    }

    /// Команд в самом длинном списке.
    pub fn longest(&self) -> usize {
        self.lists.iter().map(Vec::len).max().unwrap_or(0)
    }
}

/// Модель кирпичами нескольких размеров. Луч глаза довольствуется мелкими (полоса
/// полкирпича): дальше полосы ему хватает нижней оценки. А тени и затенение в углах
/// считают полутень по настоящему расстоянию до `near` (у тени до `max(0,15, 2t/k)`);
/// если мелкий кирпич ответил только оценкой, а она ближе `near`, спрашиваем кирпичи в 4
/// раза крупнее (полоса тоже полкирпича), и так до одного кирпича на всю модель. Так же
/// у деталей-предметов: шар-граница дальше `near` — оценка, ближе — точный расчёт.
#[derive(Clone, Debug)]
pub struct BrickLevels {
    /// От мелких к крупным; программа у всех одна и та же.
    pub levels: Vec<BrickLists>,
}

impl BrickLevels {
    /// Кирпичи стороны `side`, потом в 4, 16… раз крупнее, пока кирпич не станет больше
    /// модели; полоса у всех — полкирпича.
    pub fn build(shape: &Shape3, side: f32) -> Result<Self, CompileError> {
        let extent = shape
            .bounds_box()
            .map_or(2.0, |(lo, hi)| (hi - lo).max_element());
        let mut levels = vec![BrickLists::build(shape, side, side * 0.5)?];
        let mut s = side;
        while s < extent {
            s *= 4.0;
            levels.push(BrickLists::build(shape, s, s * 0.5)?);
        }
        Ok(Self { levels })
    }

    /// Расстояние, материал и сколько примитивов посчитано: точное, пока ближе `near`,
    /// а дальше — нижняя оценка с материалом [`ESTIMATE_MATERIAL`] (как у шара-границы).
    pub fn distance_near(&self, p: Vec3, near: f32) -> ((f32, u32), usize) {
        let mut prims = 0;
        let mut out = (f32::MAX, ESTIMATE_MATERIAL);
        for level in &self.levels {
            let (r, n) = level.distance_material(p);
            prims += n;
            out = r;
            if r.1 != ESTIMATE_MATERIAL || r.0 >= near {
                break;
            }
        }
        (out, prims)
    }

    /// Программа для сцены: слова упакованы так, как читает шейдер (`sdf_object` в
    /// `include/sdf3d.slang`, [`packed_distance`] здесь). `None` — модель не влезает в
    /// 16-битные номера (больше 65 535 команд или 32 767 списков в размере) или в 1 023
    /// кирпича по стороне.
    pub fn to_program(&self) -> Option<Program> {
        let first = self.levels.first()?;
        Some(Program {
            words: self.pack()?,
            bounds: first.program.bounds,
            bounds_box: first.program.bounds_box,
            bricked: true,
            ..Program::default()
        })
    }

    /// Упаковка: заголовок [`HEADER_WORDS`] (размеров, где адреса команд, где программа),
    /// по [`LEVEL_WORDS`] на размер, потом на каждый размер кирпичи по 16 бит, адреса
    /// списков и списки по 16 бит (длина со старшим битом «цепочка», номера команд), в конце
    /// адреса команд и программа модели. Адреса — от начала упаковки.
    pub fn pack(&self) -> Option<Vec<u32>> {
        let program = &self.levels.first()?.program;
        let commands = program.commands();
        if commands.len() > 0xffff {
            return None;
        }
        let number: HashMap<u32, u16> = commands
            .iter()
            .enumerate()
            .map(|(n, &at)| (at, n as u16))
            .collect();
        let mut out = vec![0u32; HEADER_WORDS + LEVEL_WORDS * self.levels.len()];
        out[0] = self.levels.len() as u32;
        for (l, level) in self.levels.iter().enumerate() {
            let d = level.dims.as_uvec3();
            if level.lists.len() > 0x7fff
                || d.max_element() > 1023
                || level.program.words != program.words
            {
                return None;
            }
            let mut halves: Vec<u16> = Vec::new();
            let mut table = Vec::with_capacity(level.lists.len());
            for list in &level.lists {
                if list.len() > 0x7fff {
                    return None;
                }
                table.push(halves.len() as u32);
                // Старший бит длины — список цепочкой (на стеке не больше двух значений):
                // шейдер считает такой без стека, в регистрах.
                let chain = if level.is_chain(list) { 0x8000 } else { 0 };
                halves.push(list.len() as u16 | chain);
                halves.extend(list.iter().map(|at| number[at]));
            }
            let cells: Vec<u16> = level
                .cells
                .iter()
                .map(|&c| {
                    if c & EMPTY != 0 {
                        0x8000 | (c & MAX_EMPTY_RUN) as u16
                    } else {
                        c as u16
                    }
                })
                .collect();
            let h = HEADER_WORDS + LEVEL_WORDS * l;
            out[h..h + 3].copy_from_slice(&level.origin.to_array().map(f32::to_bits));
            out[h + 3] = level.side.to_bits();
            out[h + 4] = d.x | (d.y << 10) | (d.z << 20);
            out[h + 5] = level.reach.to_bits();
            out[h + 6] = out.len() as u32;
            out.extend(pairs(&cells));
            out[h + 7] = out.len() as u32;
            out.extend(table);
            out[h + 8] = out.len() as u32;
            out.extend(pairs(&halves));
        }
        out[1] = out.len() as u32;
        out.extend(commands);
        out[2] = out.len() as u32;
        out.extend(&program.words);
        Some(out)
    }

    /// Слов в упаковке.
    pub fn words(&self) -> usize {
        self.pack().map_or(0, |w| w.len())
    }
}

/// Рисовать тяжёлые неподвижные модели кирпичами со списками (С.0ж): переключатель на
/// панели и режим замера IsoClay. Пока выключен: включится, когда замер на ПК подтвердит.
pub static BRICK_LISTS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

thread_local! {
    /// Переключатель только этого потока ([`force_in_thread`]); `None` — общий.
    static FORCED: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
}

/// Включены ли кирпичи со списками: в этом потоке, если их переключили
/// [`force_in_thread`], иначе общий [`BRICK_LISTS`].
pub fn brick_lists() -> bool {
    FORCED
        .with(|f| f.get())
        .unwrap_or_else(|| BRICK_LISTS.load(std::sync::atomic::Ordering::Relaxed))
}

/// Включает или выключает кирпичи только в этом потоке, пока жив ответ. Для тестов:
/// общий [`BRICK_LISTS`] задел бы упаковки тестов в соседних потоках.
pub fn force_in_thread(on: bool) -> ForcedInThread {
    ForcedInThread(FORCED.with(|f| f.replace(Some(on))))
}

/// Ответ [`force_in_thread`]: при сбросе возвращает прежний переключатель потока.
pub struct ForcedInThread(Option<bool>);

impl Drop for ForcedInThread {
    fn drop(&mut self) {
        FORCED.with(|f| f.set(self.0));
    }
}

/// Сторона мелкого кирпича у модели до 2,6 м (на стенде лучше всего, С.0ж).
pub const SIDE: f32 = 0.055;
/// У модели крупнее мелких кирпичей по самой длинной стороне не больше стольких: дом в
/// 20 м иначе дал бы десятки миллионов кирпичей.
pub const MAX_SIDE_BRICKS: f32 = 48.0;
/// Модель меньше чем из стольких примитивов кирпичами не делится: ей и так дёшево.
pub const MIN_PRIMS: usize = 8;

/// Программа сцены для формы кирпичами со списками или `None`, если форма для них не
/// годится: части движутся друг относительно друга, есть поля слоя или кирпичи поля, форма
/// бесконечна, примитивов меньше [`MIN_PRIMS`] или модель не влезает в упаковку.
pub fn scene_program(shape: &Shape3) -> Option<Program> {
    if shape.morphs() || crate::shape3d::holds_textures(shape) {
        return None;
    }
    let (lo, hi) = shape.bounds_box()?;
    let program = compile_long(shape, false).ok()?;
    let prims = program
        .commands()
        .iter()
        .filter(|&&at| program.words[at as usize] & 0xff == crate::shape3d::op::PRIM)
        .count();
    if prims < MIN_PRIMS {
        return None;
    }
    let side = SIDE.max((hi - lo).max_element() / MAX_SIDE_BRICKS);
    BrickLevels::build(shape, side).ok()?.to_program()
}

/// Слов в заголовке упаковки ([`BrickLevels::pack`]): размеров, где адреса команд, где
/// программа, 1 запасное. `BRICKS_HEADER_WORDS` в `include/sdf3d.slang` — менять вместе.
pub const HEADER_WORDS: usize = 4;
/// Слов на размер кирпичей: угол решётки (3), сторона, кирпичей по осям (по 10 бит),
/// полоса, где кирпичи, адреса списков и списки, 1 запасное. `BRICKS_LEVEL_WORDS` в
/// `include/sdf3d.slang`.
pub const LEVEL_WORDS: usize = 10;

/// Пары 16-битных чисел в слова: первое — в младших битах.
fn pairs(h: &[u16]) -> Vec<u32> {
    h.chunks(2)
        .map(|c| u32::from(c[0]) | (u32::from(c.get(1).copied().unwrap_or(0)) << 16))
        .collect()
}

/// Расстояние вне решётки: до неё плюс полоса (решётка шире коробки модели на полосу).
fn outside_grid(origin: Vec3, side: f32, dims: IVec3, reach: f32, p: Vec3) -> f32 {
    let hi = origin + dims.as_vec3() * side;
    (origin - p).max(p - hi).max(Vec3::ZERO).length() + reach
}

/// Шаг в пустом кирпиче, от которого до непустого `n` кирпичей по Чебышёву: между ними
/// `n − 1` целых пустых, а в самом пустом кирпиче формы нет ближе полосы.
fn empty_step(n: u32, side: f32, reach: f32) -> f32 {
    reach.max((n as f32 - 1.0) * side)
}

/// Расстояние по упакованным словам ([`BrickLevels::pack`]) — зеркало `sdf_object` в
/// `include/sdf3d.slang`: расстояние, материал и сколько примитивов посчитано. Точное,
/// пока ближе `near`; дальше — нижняя оценка с материалом [`ESTIMATE_MATERIAL`].
pub fn packed_distance(w: &[u32], p: Vec3, near: f32) -> ((f32, u32), usize) {
    let (count, commands_at, program_at) = (w[0] as usize, w[1] as usize, w[2] as usize);
    let mut prims = 0;
    let mut out = (f32::MAX, ESTIMATE_MATERIAL);
    for l in 0..count {
        let (r, n) = packed_level(
            w,
            HEADER_WORDS + LEVEL_WORDS * l,
            commands_at,
            program_at,
            p,
        );
        prims += n;
        out = r;
        if r.1 != ESTIMATE_MATERIAL || r.0 >= near {
            break;
        }
    }
    (out, prims)
}

/// Какая деталь модели дала материал в точке `p` (Мт.4, сплошной материал в осях детали):
/// номер первого слова её команды в `w`. Берётся список того размера кирпичей, где `p` в
/// полосе поля модели; вне полос — `None`. Зеркало `sdf_object_part` в шейдере.
pub fn packed_part(w: &[u32], p: Vec3) -> Option<crate::shape3d::PartHit> {
    let (count, commands_at, program_at) = (w[0] as usize, w[1] as usize, w[2] as usize);
    for l in 0..count {
        let h = HEADER_WORDS + LEVEL_WORDS * l;
        let Some(offsets) = level_list(w, h, commands_at, p) else {
            continue;
        };
        let reach = f32::from_bits(w[h + 5]);
        let ((d, _), _) = crate::shape3d::listed_distance(&w[program_at..], &offsets, p);
        if d.abs() < reach {
            return crate::shape3d::listed_part(&w[program_at..], &offsets, p).map(|h| {
                crate::shape3d::PartHit {
                    index: h.index + program_at,
                    ..h
                }
            });
        }
    }
    None
}

/// Список команд кирпича под точкой `p` в размере с заголовком `h` (номера первых слов в
/// программе модели); `None` — вне решётки или пустой кирпич.
fn level_list(w: &[u32], h: usize, commands_at: usize, p: Vec3) -> Option<Vec<u32>> {
    let f = |i: usize| f32::from_bits(w[i]);
    let origin = Vec3::new(f(h), f(h + 1), f(h + 2));
    let side = f(h + 3);
    let packed = w[h + 4];
    let dims = IVec3::new(
        (packed & 1023) as i32,
        ((packed >> 10) & 1023) as i32,
        (packed >> 20) as i32,
    );
    let (cells_at, table_at, data_at) = (w[h + 6] as usize, w[h + 7] as usize, w[h + 8] as usize);
    let c = ((p - origin) / side).floor().as_ivec3();
    if c.cmplt(IVec3::ZERO).any() || c.cmpge(dims).any() {
        return None;
    }
    let half = |base: usize, k: usize| (w[base + k / 2] >> ((k % 2) * 16)) & 0xffff;
    let cell = half(cells_at, (c.x + dims.x * (c.y + dims.y * c.z)) as usize);
    if cell & 0x8000 != 0 {
        return None;
    }
    let list = w[table_at + cell as usize] as usize;
    let len = (half(data_at, list) & 0x7fff) as usize;
    Some(
        (1..=len)
            .map(|k| w[commands_at + half(data_at, list + k) as usize])
            .collect(),
    )
}

/// Один размер кирпичей упаковки: заголовок размера с `h`.
fn packed_level(
    w: &[u32],
    h: usize,
    commands_at: usize,
    program_at: usize,
    p: Vec3,
) -> ((f32, u32), usize) {
    let f = |i: usize| f32::from_bits(w[i]);
    let origin = Vec3::new(f(h), f(h + 1), f(h + 2));
    let (side, reach) = (f(h + 3), f(h + 5));
    let packed = w[h + 4];
    let dims = IVec3::new(
        (packed & 1023) as i32,
        ((packed >> 10) & 1023) as i32,
        (packed >> 20) as i32,
    );
    let (cells_at, table_at, data_at) = (w[h + 6] as usize, w[h + 7] as usize, w[h + 8] as usize);
    let c = ((p - origin) / side).floor().as_ivec3();
    if c.cmplt(IVec3::ZERO).any() || c.cmpge(dims).any() {
        let d = outside_grid(origin, side, dims, reach, p);
        return ((d, ESTIMATE_MATERIAL), 0);
    }
    let half = |base: usize, k: usize| (w[base + k / 2] >> ((k % 2) * 16)) & 0xffff;
    let i = (c.x + dims.x * (c.y + dims.y * c.z)) as usize;
    let cell = half(cells_at, i);
    if cell & 0x8000 != 0 {
        return (
            (empty_step(cell & 0x7fff, side, reach), ESTIMATE_MATERIAL),
            0,
        );
    }
    let list = w[table_at + cell as usize] as usize;
    let len = (half(data_at, list) & 0x7fff) as usize;
    let offsets: Vec<u32> = (1..=len)
        .map(|k| w[commands_at + half(data_at, list + k) as usize])
        .collect();
    let ((d, m), prims) = crate::shape3d::listed_distance(&w[program_at..], &offsets, p);
    clamp_band(d, m, reach, prims)
}

/// Ответ кирпича: в полосе `±reach` — поле модели; дальше снаружи — полоса, внутри — само
/// число (настоящее тоже глубже полосы), и то и другое только оценка.
fn clamp_band(d: f32, m: u32, reach: f32, prims: usize) -> ((f32, u32), usize) {
    if d >= reach {
        ((reach, ESTIMATE_MATERIAL), prims)
    } else if d <= -reach {
        ((d, ESTIMATE_MATERIAL), prims)
    } else {
        ((d, m), prims)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sphere(r: f32, at: [f32; 3]) -> Shape3 {
        Shape3::Sphere { radius: r }.at(at)
    }

    /// Точки в коробке решёткой.
    fn points(lo: Vec3, hi: Vec3, n: usize) -> impl Iterator<Item = Vec3> {
        (0..n * n * n).map(move |i| {
            let t = Vec3::new(
                (i % n) as f32 + 0.37,
                ((i / n) % n) as f32 + 0.61,
                (i / (n * n)) as f32 + 0.13,
            ) / n as f32;
            lo + (hi - lo) * t
        })
    }

    /// Деталь у модели кирпичами (Мт.4) та же, что у её полной программы: те же оси.
    #[test]
    fn bricked_model_finds_the_same_part() {
        use crate::shape3d::part_frame;
        let board = |at: [f32; 3], turn: [f32; 3]| {
            Shape3::Box {
                size: [0.6, 0.1, 0.2],
                round: 0.0,
            }
            .placed(at, turn)
        };
        let shape = Shape3::Union {
            shapes: vec![
                board([0.0, 0.0, 0.0], [0.0, 0.0, 0.0]),
                board([0.1, 0.3, 0.0], [0.0, 40.0, 15.0]),
                sphere(0.15, [-0.4, 0.2, 0.1]),
                // Доска с выемкой: дно выемки — срез (Мт.3) и в модели кирпичами.
                Shape3::Subtract {
                    base: Box::new(board([0.0, -0.3, 0.0], [0.0, 0.0, 0.0])),
                    cut: vec![sphere(0.1, [0.2, -0.25, 0.0])],
                    smooth: 0.0,
                },
            ],
            smooth: 0.0,
        };
        let full = crate::shape3d::compile_with(&shape, false).unwrap();
        let packed = BrickLevels::build(&shape, 0.05)
            .unwrap()
            .to_program()
            .unwrap();
        let (lo, hi) = shape.bounds_box().unwrap();
        let (mut found, mut cuts) = (0, 0);
        for p in points(lo, hi, 30) {
            // Только точки у поверхности: там освещение ищет деталь.
            if full.distance(p).0.abs() > 0.01 {
                continue;
            }
            let (Some(a), Some(b)) = (full.part_at(p), packed.part_at(p)) else {
                panic!("деталь не нашлась в {p}");
            };
            assert_eq!(
                part_frame(&full.words, a.index),
                part_frame(&packed.words, b.index),
                "{p}"
            );
            assert_eq!(a.cut, b.cut, "{p}");
            cuts += usize::from(a.cut);
            found += 1;
        }
        assert!(found > 50, "{found}");
        assert!(cuts > 3, "точки на дне выемки: {cuts}");
    }

    /// Поле кирпичей совпадает с полем модели в полосе и не больше его за полосой.
    fn check(shape: &Shape3, side: f32, reach: f32) -> BrickLists {
        let lists = BrickLists::build(shape, side, reach).unwrap();
        let (lo, hi) = shape.bounds_box().unwrap();
        let full = crate::shape3d::compile_with(shape, false).unwrap();
        // Каждый список — выборка из программы модели: ничего не дописано.
        assert_eq!(lists.program.words.len(), full.words.len());
        let levels = BrickLevels::build(shape, side).unwrap();
        let packed = levels.to_program().unwrap();
        assert!(packed.bricked && !packed.chain() && packed.plane().is_none());
        for p in points(lo - Vec3::splat(0.2), hi + Vec3::splat(0.2), 40) {
            let want = full.distance(p).0;
            let got = lists.distance_counted(p).0;
            // Упаковка для шейдера считает ровно то же, что размеры кирпичей.
            for near in [0.0, side, 0.3, f32::INFINITY] {
                assert_eq!(
                    packed_distance(&packed.words, p, near),
                    levels.distance_near(p, near),
                    "в {p}, near {near}"
                );
                // Ближе `near` — точно, дальше — не больше настоящего.
                let ((d, m), _) = levels.distance_near(p, near);
                if want.abs() < near.min(0.5) {
                    assert!(
                        (d - want).abs() < 1e-4,
                        "в {p}, near {near}: {d} против {want}"
                    );
                    assert_ne!(m, ESTIMATE_MATERIAL);
                } else if want > 0.0 {
                    assert!(
                        d <= want + 1e-4,
                        "оценка больше расстояния в {p}: {d} > {want}"
                    );
                }
            }
            // Программа сцены на процессоре — всё поле точно.
            assert!((packed.distance(p).0 - want).abs() < 1e-4 || want > 0.5);
            if want.abs() < reach * 0.99 {
                assert!(
                    (got - want).abs() < 1e-4,
                    "в полосе в {p}: кирпичи {got}, модель {want}"
                );
            } else if want > 0.0 {
                assert!(
                    got <= want + 1e-4,
                    "шаг больше расстояния в {p}: {got} > {want}"
                );
                assert!(got >= reach * 0.99 - 1e-4, "за полосой в {p}: {got}");
            }
        }
        lists
    }

    #[test]
    fn far_union_parts_are_dropped() {
        let shape = Shape3::Union {
            shapes: vec![sphere(0.3, [0.0; 3]), sphere(0.3, [2.0, 0.0, 0.0])],
            smooth: 0.0,
        };
        let near = prune(&shape, (Vec3::splat(-0.1), Vec3::splat(0.1)), 0.05).unwrap();
        assert!(matches!(near, Shape3::Move { .. }), "{near:?}");
        assert!(prune(&shape, (Vec3::splat(5.0), Vec3::splat(5.1)), 0.05).is_none());
    }

    #[test]
    fn far_keep_drops_everything_before_it() {
        let edits = vec![
            Edit::add(sphere(0.5, [0.0; 3])),
            Edit::with(EditOp::Keep, 0.0, sphere(0.3, [3.0, 0.0, 0.0])),
            Edit::add(sphere(0.2, [0.0, 0.25, 0.0])),
        ];
        let got = prune_stack(&edits, (Vec3::splat(-0.05), Vec3::splat(0.05)), 0.05).unwrap();
        // Осталась только последняя правка: шар до «общего» пропал вместе с ним.
        assert_eq!(got, sphere(0.2, [0.0, 0.25, 0.0]));
    }

    #[test]
    fn hard_union_matches_model_in_band() {
        let shape = Shape3::Union {
            shapes: (0..12)
                .map(|i| sphere(0.12, [i as f32 * 0.2 - 1.1, (i % 3) as f32 * 0.1, 0.0]))
                .collect(),
            smooth: 0.0,
        };
        let lists = check(&shape, 0.1, 0.05);
        // У каждого кирпича не больше трёх шаров из двенадцати.
        let most = lists.longest();
        let all = lists.program.commands().len();
        assert!(most * 3 <= all, "{most} из {all} команд");
    }

    #[test]
    fn smooth_stack_with_cuts_matches_model_in_band() {
        let mut edits = vec![Edit::add(Shape3::Box {
            size: [1.2, 0.6, 0.6],
            round: 0.05,
        })];
        for i in 0..10 {
            let x = i as f32 * 0.12 - 0.55;
            let op = if i % 3 == 2 { EditOp::Cut } else { EditOp::Add };
            edits.push(Edit::with(
                op,
                0.06,
                sphere(0.09, [x, 0.3, (i % 2) as f32 * 0.2 - 0.1]),
            ));
        }
        edits.push(Edit::with(
            EditOp::Keep,
            0.04,
            Shape3::Box {
                size: [1.0, 2.0, 2.0],
                round: 0.0,
            },
        ));
        check(&Shape3::Stack { edits }, 0.08, 0.04);
    }

    #[test]
    fn moved_mirrored_and_repeated_shapes_match_model_in_band() {
        let leg = Shape3::Capsule {
            height: 0.4,
            radius: 0.05,
        };
        let shape = Shape3::Union {
            shapes: vec![
                Shape3::Box {
                    size: [1.0, 0.1, 0.6],
                    round: 0.02,
                },
                Shape3::Mirror {
                    axis: crate::shape3d::Axis::X,
                    smooth: 0.03,
                    shape: Box::new(leg.clone().placed([0.4, -0.25, 0.2], [0.0, 0.0, 15.0])),
                },
                Shape3::Repeat {
                    count: 5,
                    step: [0.2, 0.0, 0.0],
                    smooth: 0.0,
                    shape: Box::new(sphere(0.04, [-0.4, 0.08, -0.2])),
                },
            ],
            smooth: 0.02,
        };
        check(&shape, 0.06, 0.03);
    }

    #[test]
    fn empty_bricks_let_rays_jump() {
        let shape = sphere(0.1, [0.0; 3]);
        let lists = BrickLists::build(
            &Shape3::Union {
                shapes: vec![shape, sphere(0.1, [1.5, 0.0, 0.0])],
                smooth: 0.0,
            },
            0.05,
            0.025,
        )
        .unwrap();
        // Между шарами кирпичи пустые, и шаг в середине больше полосы.
        let (d, prims) = lists.distance_counted(Vec3::new(0.75, 0.0, 0.0));
        assert_eq!(prims, 0);
        assert!(d > 0.3, "{d}");
        assert!(d <= 0.65, "{d}");
    }
}
