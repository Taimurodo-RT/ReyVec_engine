//! Проверки `reyvec_sdf::grid3d` на сценах «3D» из файла (переехали из `reyvec-sdf` в
//! шаге Д.7в: файл сцены 3D теперь здесь).

use glam::Vec3;
use reyvec_sdf::grid3d::*;
use reyvec_sdf::shape3d::Program;

use reyvec_sdf::shape3d::{Shape3, compile};

fn programs(text: &str) -> Vec<Program> {
    let scene = crate::SpaceScene::parse(text).unwrap();
    scene
        .frame(1.3)
        .shapes
        .iter()
        .map(|s| compile(s).unwrap())
        .collect()
}

fn exact(objects: &[Program], p: Vec3) -> f32 {
    objects
        .iter()
        .map(|o| o.distance(p).0)
        .fold(f32::INFINITY, f32::min)
}

/// Как строится сетка: по коробкам (как сейчас) и по шарам (как до 8.8а).
const BOTH: [GridOptions; 2] = [
    GridOptions {
        free: true,
        boxes: true,
        object_boxes: true,
    },
    GridOptions {
        free: true,
        boxes: false,
        object_boxes: false,
    },
];

fn build(objects: &[Program], options: GridOptions) -> Grid {
    let field = reyvec_sdf::shape3d::level_field_object(objects).map(|i| i as u32);
    Grid::build_with(objects, field, options)
}

fn check(objects: &[Program]) {
    for options in BOTH {
        check_with(objects, options);
    }
}

fn check_with(objects: &[Program], options: GridOptions) {
    let grid = build(objects, options);
    assert!(grid.cells.len() <= MAX_CELLS);
    let mut seed = 12345u32;
    let mut rnd = || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed as f32 / u32::MAX as f32
    };
    let lo = grid.origin - 3.0;
    let size = grid.cell * Vec3::from(grid.dims.map(|d| d as f32)) + 6.0;
    for _ in 0..20000 {
        let p = lo + Vec3::new(rnd(), rnd(), rnd()) * size;
        let truth = exact(objects, p);
        let (d, m) = grid.near(objects, p, 1e9);
        // Оценка никогда не больше правды: шагать по ней безопасно.
        assert!(d <= truth + 1e-4, "{p}: сетка {d}, правда {truth}");
        // Вблизи формы ответ точный и с материалом.
        if truth < grid.margin.min(0.2) {
            assert!((d - truth).abs() < 1e-4, "{p}: сетка {d}, правда {truth}");
            assert!(m.is_some());
        }
    }
}

#[test]
fn grid_never_overestimates_example_scene() {
    check(&programs(crate::space_file::EXAMPLE));
}

#[test]
fn grid_never_overestimates_stress_scene() {
    check(&programs(include_str!(
        "../../../../scenes/3d/stress.rspace"
    )));
}

/// Свободное расстояние клетки (7.18д4) — точное расстояние от её коробки до
/// ближайшей границы объекта (коробки или шара, 8.8а), округлённое вниз до миллиметра
/// (и −1 мм), и не больше FREE_CAP; в пустых местах шаг начинается заметно дальше клетки.
fn free_matches_brute(objects: &[Program]) {
    for options in BOTH {
        let (longer, cells) = free_matches_brute_with(objects, options);
        assert!(
            longer * 4 > cells,
            "{options:?}: дальше двух клеток шаг начинается в {longer} из {cells}"
        );
    }
}

/// Сверка с перебором; ответ — в скольких клетках шаг начинается дальше двух клеток
/// и сколько клеток всего.
fn free_matches_brute_with(objects: &[Program], options: GridOptions) -> (usize, usize) {
    let grid = build(objects, options);
    let [nx, ny, _] = grid.dims.map(|d| d as usize);
    let mut longer = 0;
    for (k, c) in grid.cells.iter().enumerate() {
        let (x, y, z) = (k % nx, (k / nx) % ny, k / (nx * ny));
        let lo = grid.origin + Vec3::new(x as f32, y as f32, z as f32) * grid.cell;
        let hi = lo + grid.cell;
        let free = f32::from(c.free_mm) * 0.001;
        let listed = &grid.items[c.start as usize..(c.start + c.count) as usize];
        let brute = objects
            .iter()
            .enumerate()
            .filter(|(i, o)| o.bounds.is_some() && !listed.contains(&(*i as u32)))
            .map(|(_, o)| match (o.bounds_box, o.bounds) {
                (Some((blo, bhi)), _) if options.boxes => {
                    (blo - hi).max(lo - bhi).max(Vec3::ZERO).length()
                }
                (_, Some((cc, r))) => (cc.distance(cc.clamp(lo, hi)) - r.max(0.0)).max(0.0),
                _ => unreachable!(),
            })
            .fold(FREE_CAP, f32::min);
        assert!(
            free <= (brute - 0.0009).max(0.0),
            "клетка {k}: {free} > {brute}"
        );
        assert!(
            free >= brute - 0.0021,
            "клетка {k}: {free} намного меньше {brute}"
        );
        assert!(grid.start(k) >= grid.margin);
        longer += usize::from(grid.start(k) > 2.0 * grid.margin);
    }
    (longer, grid.cells.len())
}

#[test]
fn free_distance_is_exact_and_conservative() {
    free_matches_brute(&programs(crate::space_file::EXAMPLE));
    free_matches_brute(&programs(include_str!(
        "../../../../scenes/3d/stress.rspace"
    )));
}

/// Без свободного расстояния (сравнение на панели) шаг начинается с margin, как до
/// 7.18д4; с ним — не ближе, а вблизи формы ответ тот же.
#[test]
fn free_never_shortens_steps() {
    let objects = programs(include_str!("../../../../scenes/3d/stress.rspace"));
    let grid = Grid::build(&objects);
    let mut old = grid.clone();
    old.clear_free();
    assert!(old.cells.iter().all(|c| c.free_mm == 0));
    let mut seed = 99u32;
    let mut rnd = || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed as f32 / u32::MAX as f32
    };
    let size = grid.cell * Vec3::from(grid.dims.map(|d| d as f32));
    let mut longer = 0;
    for _ in 0..20000 {
        let p = grid.origin + Vec3::new(rnd(), rnd(), rnd()) * size;
        let (d, _) = grid.near(&objects, p, 1e9);
        let (d0, _) = old.near(&objects, p, 1e9);
        assert!(d >= d0, "{p}: {d} < {d0}");
        if exact(&objects, p) < grid.margin.min(0.2) {
            assert_eq!(d.to_bits(), d0.to_bits(), "{p}");
        }
        longer += usize::from(d > d0);
    }
    assert!(longer > 2000, "длиннее в {longer} точках");
}

/// Цех на тысячу предметов (8.7): по шарам 60-метровые стены попадали почти в каждую
/// клетку, а клетка росла до 3 м (до 63 объектов в списке). По коробкам (8.8а) клетка
/// мельче, а списки короче; сетка по-прежнему честная.
#[test]
fn factory_grid_lists_are_short() {
    let dir = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenes/3d"));
    let text = include_str!("../../../../scenes/3d/factory.rspace");
    let frame = crate::SpaceScene::parse_in(text, Some(dir))
        .unwrap()
        .frame(1.3);
    // Как на видеокарте: предметы, потом невидимые заменители станков.
    let objects: Vec<Program> = frame
        .shapes
        .iter()
        .chain(&frame.proxies)
        .map(|s| compile(s).unwrap())
        .collect();
    let stats = |options| {
        let grid = build(&objects, options);
        let longest = grid.cells.iter().map(|c| c.count).max().unwrap();
        let filled: Vec<u32> = grid
            .cells
            .iter()
            .map(|c| c.count)
            .filter(|&c| c > 0)
            .collect();
        let mean = filled.iter().sum::<u32>() as f32 / filled.len() as f32;
        (grid.cell, grid.dims, longest, mean, grid.words())
    };
    let boxes = stats(BOTH[0]);
    let spheres = stats(BOTH[1]);
    println!("коробки {boxes:?}, шары {spheres:?}");
    assert!(
        boxes.0 < spheres.0 * 0.5,
        "клетка {} и {}",
        boxes.0,
        spheres.0
    );
    assert!(boxes.2 <= 24, "в клетке {} объектов", boxes.2);
    assert!(
        boxes.2 * 2 < spheres.2,
        "списки {} и {}",
        boxes.2,
        spheres.2
    );
    // Сетка не съедает буфер кадра (MAX_WORDS = 2М слов).
    assert!(boxes.4 < 400_000, "сетка {} слов", boxes.4);
    check(&objects);
    for options in BOTH {
        free_matches_brute_with(&objects, options);
    }
}

/// Сетка с готовым вкладом неподвижного (8.8б) та же до бита, что посчитанная
/// целиком, кадр за кадром; неподвижное пересчитывается, только когда меняется
/// набор объектов.
#[test]
fn cached_grid_matches_full_build() {
    let dir = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenes/3d"));
    let factory = crate::SpaceScene::parse_in(
        include_str!("../../../../scenes/3d/factory.rspace"),
        Some(dir),
    )
    .unwrap();
    let stress =
        crate::SpaceScene::parse(include_str!("../../../../scenes/3d/stress.rspace")).unwrap();
    for (name, scene) in [("завод", &factory), ("стресс", &stress)] {
        let frame = |t: f32| -> Vec<Program> {
            let f = scene.frame(t);
            f.shapes
                .iter()
                .chain(&f.proxies)
                .zip(&f.still)
                .map(|(s, &still)| Program {
                    still,
                    ..compile(s).unwrap()
                })
                .collect()
        };
        for options in BOTH {
            let mut cache = GridCache::default();
            for k in 0..4 {
                let objects = frame(1.0 + k as f32 * 0.016);
                let field = reyvec_sdf::shape3d::level_field_object(&objects).map(|i| i as u32);
                let cached = Grid::build_cached(&objects, field, options, &mut cache);
                let full = Grid::build_with(&objects, field, options);
                assert!(cached == full, "{name} {options:?}, кадр {k}");
            }
            // Неподвижное раскладывается в первом кадре, дальше берётся готовым.
            assert_eq!(cache.rebuilds, 1, "{name} {options:?}");
            assert!(cache.moved < 400, "{name}: заново {}", cache.moved);
            // Отсев по взгляду убрал движущийся объект: номера неподвижного за ним
            // сдвинулись, но готовое подходит (номера в парах переписаны). Убранное
            // неподвижное — пересчёт.
            let moving = frame(1.0)
                .iter()
                .position(|p| !p.still && p.bounds.is_some());
            for (k, drop) in [moving, moving, None, Some(1)].into_iter().enumerate() {
                let mut objects = frame(1.064 + k as f32 * 0.016);
                if let Some(d) = drop {
                    objects.remove(d);
                }
                let field = reyvec_sdf::shape3d::level_field_object(&objects).map(|i| i as u32);
                let before = cache.rebuilds;
                let cached = Grid::build_cached(&objects, field, options, &mut cache);
                assert!(
                    cached == Grid::build_with(&objects, field, options),
                    "{name} {options:?}, без {drop:?}"
                );
                let still_removed = k == 3 && frame(1.0)[1].still;
                assert_eq!(
                    cache.rebuilds - before,
                    usize::from(still_removed),
                    "{name}: шаг {k}"
                );
            }
        }
    }
}

/// Предметы города «большой мир» — как на видеокарте, с флагами неподвижности.
fn world(time: f32) -> Vec<Program> {
    let scene =
        crate::SpaceScene::parse(include_str!("../../../../scenes/3d/world.rspace")).unwrap();
    let f = scene.frame(time);
    f.shapes
        .iter()
        .zip(&f.still)
        .map(|(s, &still)| Program {
            still,
            ..compile(s).unwrap()
        })
        .collect()
}

/// Мелкая сетка (8.10б): в городе на 800 м с холмами она ложится на город (а не на
/// холмы и небо), её клетка в разы мельче, списки у земли короче в разы, и ответ по
/// ней так же никогда не больше правды. Слова для видеокарты читаются так же, как
/// считает зеркало; сетка с готовым неподвижным та же, что посчитанная целиком.
#[test]
fn fine_grid_covers_the_town() {
    let objects = world(1.0);
    let grid = build(&objects, GridOptions::default());
    let fine = grid.fine.as_deref().expect("у города есть мелкая сетка");
    assert!(fine.cells.len() <= FINE_MAX_CELLS + FINE_MAX_CELLS / 8);
    assert!(fine.cell * 3.0 < grid.cell, "{} и {}", fine.cell, grid.cell);
    let size = fine.cell * Vec3::from(fine.dims.map(|d| d as f32));
    assert!(
        size.y < 20.0,
        "мелкая сетка по высоте домов, а не холмов: {size}"
    );
    assert!(size.x > 300.0 && size.z > 300.0, "весь город: {size}");
    // Точки у земли в городе: длина списка в мелкой сетке и в крупной.
    let mut seed = 777u32;
    let mut rnd = || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed as f32 / u32::MAX as f32
    };
    let (mut coarse_sum, mut fine_sum) = (0u64, 0u64);
    for _ in 0..20000 {
        let p = fine.origin + Vec3::new(rnd(), rnd(), rnd()) * size;
        let (Some(a), Some(b)) = (grid.cell_at(p), fine.cell_at(p)) else {
            continue;
        };
        coarse_sum += u64::from(grid.cells[a].count);
        fine_sum += u64::from(fine.cells[b].count);
        let truth = exact(&objects, p);
        let (d, m) = grid.near(&objects, p, 1e9);
        assert!(d <= truth + 1e-4, "{p}: сетка {d}, правда {truth}");
        if truth < 0.2 {
            assert!((d - truth).abs() < 1e-4, "{p}: сетка {d}, правда {truth}");
            assert!(m.is_some());
        }
    }
    println!("в списке у земли: крупная {coarse_sum}, мелкая {fine_sum}");
    assert!(fine_sum * 3 < coarse_sum, "{fine_sum} и {coarse_sum}");
    // Свободное расстояние клеток мелкой сетки — по тем же правилам (на выборку).
    let [nx, ny, _] = fine.dims.map(|d| d as usize);
    for k in (0..fine.cells.len()).step_by(997) {
        let c = fine.cells[k];
        let (x, y, z) = (k % nx, (k / nx) % ny, k / (nx * ny));
        let lo = fine.origin + Vec3::new(x as f32, y as f32, z as f32) * fine.cell;
        let hi = lo + fine.cell;
        let listed = &fine.items[c.start as usize..(c.start + c.count) as usize];
        let brute = objects
            .iter()
            .enumerate()
            .filter(|(i, o)| o.bounds.is_some() && !listed.contains(&(*i as u32)))
            .filter_map(|(_, o)| o.bounds_box)
            .map(|(blo, bhi)| (blo - hi).max(lo - bhi).max(Vec3::ZERO).length())
            .fold(FREE_CAP, f32::min);
        let free = f32::from(c.free_mm) * 0.001;
        assert!(
            free <= (brute - 0.0009).max(0.0),
            "клетка {k}: {free} > {brute}"
        );
        assert!(free >= brute - 0.0021, "клетка {k}: {free} и {brute}");
        // Всё, что не в списке, не ближе клетки.
        assert!(
            brute >= fine.margin.min(FREE_CAP) - 1e-3,
            "клетка {k}: {brute}"
        );
    }
    words_match_the_mirror(&objects);
    // Кадр за кадром: место мелкой сетки не скачет, неподвижное считается один раз.
    let mut cache = GridCache::default();
    for k in 0..3 {
        let objects = world(1.0 + k as f32 * 0.016);
        let cached = Grid::build_cached(&objects, None, GridOptions::default(), &mut cache);
        let full = Grid::build_with(&objects, None, GridOptions::default());
        assert!(cached == full, "кадр {k}");
        assert!(cached.fine.is_some());
    }
    assert_eq!(cache.rebuilds, 1);
    assert_eq!(cache.fine_rebuilds(), Some(1));
}

/// Сценам в комнатах мелкая сетка не нужна: клетка у них и так по предметам.
#[test]
fn small_scenes_have_no_fine_grid() {
    let dir = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenes/3d"));
    for (name, text) in [
        (
            "stress",
            include_str!("../../../../scenes/3d/stress.rspace"),
        ),
        (
            "showroom",
            include_str!("../../../../scenes/3d/showroom.rspace"),
        ),
        (
            "effects",
            include_str!("../../../../scenes/3d/effects.rspace"),
        ),
        (
            "factory",
            include_str!("../../../../scenes/3d/factory.rspace"),
        ),
        (
            "warehouse",
            include_str!("../../../../scenes/3d/warehouse.rspace"),
        ),
        ("lamps", include_str!("../../../../scenes/3d/lamps.rspace")),
    ] {
        let f = crate::SpaceScene::parse_in(text, Some(dir))
            .unwrap()
            .frame(1.0);
        let objects: Vec<Program> = f
            .shapes
            .iter()
            .chain(&f.proxies)
            .zip(&f.still)
            .flat_map(|(s, &still)| {
                reyvec_sdf::shape3d::compile_parts(s)
                    .unwrap()
                    .into_iter()
                    .map(move |p| Program { still, ..p })
            })
            .collect();
        let grid = build(&objects, GridOptions::default());
        assert!(
            grid.fine.is_none(),
            "{name}: клетка {}, мелкая {:?}",
            grid.cell,
            grid.fine.as_ref().map(|f| (f.cell, f.dims))
        );
    }
}

#[test]
fn grid_lists_only_nearby_objects() {
    let objects = programs(include_str!("../../../../scenes/3d/stress.rspace"));
    let grid = Grid::build(&objects);
    let longest = grid.cells.iter().map(|c| c.count).max().unwrap();
    assert!(longest <= 16, "в клетке {longest} объектов");
    assert_eq!(grid.unbounded, vec![0], "пол считается всегда");
}

/// Поле слоя без прямоугольника фигуры (так будет у поля уровня, 7.18в) — бесконечный
/// объект без плоскости: в начале `unbounded`, перед плоскостями; сетку оно не
/// растягивает; за полосой его материал не известен. Поле фигуры с прямоугольником —
/// обычный объект с шаром-границей.
#[test]
fn field_layer_is_unbounded_and_its_estimate_has_no_material() {
    use reyvec_sdf::layer_field::LayerField;
    use reyvec_sdf::profile2d::Profile;
    use reyvec_sdf::shape3d::FieldRef;
    let profile = Profile::new("M -1 -1 L 1 -1 L 1 1 L -1 1 Z").unwrap();
    let shape = |layer: LayerField| {
        compile(
            &Shape3::Field {
                field: FieldRef(std::sync::Arc::new(layer)),
                depth: 0.4,
                round: 0.0,
            }
            .paint(1),
        )
        .unwrap()
    };
    let field = |band: f32| shape(LayerField::from_profile(&profile, band));
    let plain = programs(include_str!("../../../../scenes/3d/stress.rspace"));
    let mut bounded = plain.clone();
    bounded.push(field(1.0));
    let grid = Grid::build(&bounded);
    assert_eq!(
        grid.unbounded,
        vec![0],
        "поле фигуры — в клетках, как форма"
    );
    assert_eq!(grid.unbounded_solid, 0);
    check(&bounded);
    let mut objects = plain.clone();
    objects.push(shape(
        LayerField::from_profile(&profile, 1.0).without_rect(),
    ));
    let grid = Grid::build(&objects);
    let last = (objects.len() - 1) as u32;
    assert_eq!(grid.unbounded, vec![0], "поле уровня — не в списке");
    assert_eq!(grid.field, Some(last), "поле уровня считается первым");
    assert_eq!(grid.unbounded_solid, 0);
    assert_eq!(
        grid.dims,
        Grid::build(&plain).dims,
        "сетку поле не растягивает"
    );
    check(&objects);
    // Узкая полоса: далеко от квадрата поле знает только «не ближе полосы».
    let narrow = [shape(
        LayerField::from_profile(&profile, 0.05).without_rect(),
    )];
    let g = Grid::build(&narrow);
    let (d, m) = g.near(&narrow, Vec3::new(1.5, 0.0, 0.0), 1e9);
    assert_eq!(m, None, "за полосой материала нет");
    assert!(
        d > 0.05 && d < 0.5 + 1e-3,
        "{d}: от края сетки, не дальше прямоугольника"
    );
    let (d, m) = g.near(&narrow, Vec3::ZERO, 1e9);
    assert_eq!(m, Some(1));
    assert!(d < 0.0, "{d}");
    // У поля фигуры то же внутри шара-границы.
    let narrow = [field(0.05)];
    let g = Grid::build(&narrow);
    let (d, m) = g.near(&narrow, Vec3::new(1.2, 0.0, 0.0), 1e9);
    assert_eq!(m, None, "за полосой материала нет");
    assert!(d > 0.05 - 1e-3 && d < 0.2 + 1e-3, "{d}");
    let (d, m) = g.near(&narrow, Vec3::ZERO, 1e9);
    assert_eq!(m, Some(1));
    assert!(d < 0.0, "{d}");
}

#[test]
fn only_unbounded_objects_need_no_cells() {
    let floor = compile(&Shape3::Plane {
        normal: [0.0, 1.0, 0.0],
        offset: 0.0,
    })
    .unwrap();
    let grid = Grid::build(&[floor]);
    assert!(grid.cells.is_empty());
    assert_eq!(grid.unbounded, vec![0]);
}

/// Раскладка слов читается так же, как в шейдере (`scene_near` в
/// `include/space.slang`), и даёт тот же ответ, что [`Grid::near`] — и с полем уровня
/// (7.18д3), которое считается до перебора и в списки не входит.
#[test]
fn packed_words_match_the_mirror() {
    use reyvec_sdf::layer_field::LayerField;
    use reyvec_sdf::profile2d::Profile;
    use reyvec_sdf::shape3d::FieldRef;
    let plain = programs(include_str!("../../../../scenes/3d/stress.rspace"));
    let profile = Profile::new("M -3 -1 L 3 -1 L 3 1 L -3 1 Z").unwrap();
    let mut with_field = plain.clone();
    with_field.push(
        compile(
            &Shape3::Field {
                field: FieldRef(std::sync::Arc::new(
                    LayerField::from_profile(&profile, 1.0).without_rect(),
                )),
                depth: 0.3,
                round: 0.02,
            }
            .at([0.0, 0.5, 0.0])
            .paint(1),
        )
        .unwrap(),
    );
    assert!(Grid::build(&with_field).field.is_some());
    for objects in [plain, with_field] {
        words_match_the_mirror(&objects);
    }
}

/// Нормаль одним объектом (7.18д5) даёт до бита те же четыре расстояния, что и полный
/// перебор сцены без оценок, как было до 7.18д5: в точках попадания лучей по сценам
/// «3D», «нагрузка», по коробкам вплотную и по полю уровня, на котором стоит коробка.
/// Встречаются оба случая: и один объект, и вся сцена.
#[test]
fn normal_shortcut_matches_full_scene() {
    use reyvec_sdf::layer_field::LayerField;
    use reyvec_sdf::profile2d::Profile;
    use reyvec_sdf::shape3d::FieldRef;
    let boxed = |size: [f32; 3], at: [f32; 3], m: u32| {
        compile(&Shape3::Box { size, round: 0.0 }.at(at).paint(m)).unwrap()
    };
    let floor = compile(&Shape3::Plane {
        normal: [0.0, 1.0, 0.0],
        offset: 0.0,
    })
    .unwrap();
    // Коробки вплотную: на стыке ближайших двое, нормаль считает вся сцена.
    let touching = vec![
        floor.clone(),
        boxed([1.0, 1.0, 1.0], [-0.5, 0.5, 0.0], 1),
        boxed([1.0, 1.0, 1.0], [0.5, 0.5, 0.0], 2),
        boxed([1.0, 0.5, 1.0], [0.0, 1.25, 0.0], 3),
    ];
    // Плита поля уровня и коробка, стоящая на ней.
    let profile = Profile::new("M -3 -2 L 3 -2 L 3 2 L -3 2 Z").unwrap();
    let mut on_field = vec![
        compile(
            &Shape3::Field {
                field: FieldRef(std::sync::Arc::new(
                    LayerField::from_profile(&profile, 1.0).without_rect(),
                )),
                depth: 0.3,
                round: 0.02,
            }
            .paint(1),
        )
        .unwrap(),
        boxed([0.6, 0.6, 0.6], [0.0, 0.0, 0.45], 2),
    ];
    on_field.push(boxed([0.4, 0.4, 0.4], [1.5, 0.5, 0.35], 3));
    assert!(Grid::build(&on_field).field.is_some());
    let scenes = [
        programs(crate::space_file::EXAMPLE),
        programs(include_str!("../../../../scenes/3d/stress.rspace")),
        touching,
        on_field,
    ];
    let (mut single, mut whole) = (0, 0);
    for objects in &scenes {
        let grid = Grid::build(objects);
        let mut seed = 777u32;
        let mut rnd = || {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            seed as f32 / u32::MAX as f32
        };
        let lo = grid.origin - 1.0;
        let size = grid.cell * Vec3::from(grid.dims.map(|d| d as f32)) + 2.0;
        for _ in 0..4000 {
            let origin = lo + Vec3::new(rnd(), rnd(), rnd()) * size;
            let dir = (Vec3::new(rnd(), rnd(), rnd()) * 2.0 - 1.0).normalize_or_zero();
            if dir == Vec3::ZERO {
                continue;
            }
            // Шаги по лучу до попадания с той же точностью, что в шейдере.
            let mut t = 0.0;
            let mut hit = None;
            for _ in 0..200 {
                let at = origin + dir * t;
                let (d, _) = grid.near(objects, at, 1e9);
                if d < 0.0005 * t.max(1.0) {
                    hit = Some(at);
                    break;
                }
                t += d;
                if t > 40.0 {
                    break;
                }
            }
            let Some(p) = hit else { continue };
            let (fast, one) = grid.normal_samples(objects, p, t);
            let full: [f32; 4] = std::array::from_fn(|k| {
                let k = k as u32;
                let dir = Vec3::new(
                    (((k + 3) >> 1) & 1) as f32,
                    ((k >> 1) & 1) as f32,
                    (k & 1) as f32,
                ) * 2.0
                    - 1.0;
                grid.near(objects, p + dir * 0.001, 1e9).0
            });
            assert_eq!(
                fast.map(f32::to_bits),
                full.map(f32::to_bits),
                "{p} (один объект: {one}): {fast:?} против {full:?}"
            );
            if one {
                single += 1;
            } else {
                whole += 1;
            }
        }
    }
    assert!(single > 1000, "одним объектом: {single}");
    assert!(whole > 20, "всей сценой: {whole}");
}

fn words_match_the_mirror(objects: &[Program]) {
    let grid = Grid::build(objects);
    let mut w = vec![0u32; 100];
    grid.write(100, &mut w);
    assert_eq!(w.len(), 100 + grid.words());
    let f = |i: usize| f32::from_bits(w[i]);
    let g = 100;
    let from_words = |p: Vec3| -> (f32, Vec<u32>) {
        // Клетка точки в сетке с заголовком `h` (как в шейдере): её номер и число клеток.
        let cell_in = |h: usize| {
            let origin = Vec3::new(f(h), f(h + 1), f(h + 2));
            let dims = [w[h + 4], w[h + 5], w[h + 6]].map(|d| d as i64);
            let q = ((p - origin) / f(h + 3)).floor();
            let q = [q.x as i64, q.y as i64, q.z as i64];
            (0..3)
                .all(|k| q[k] >= 0 && q[k] < dims[k])
                .then(|| ((q[2] * dims[1] + q[1]) * dims[0] + q[0]) as usize)
        };
        let unbounded = w[g + 16] as usize;
        let mut list: Vec<u32> = w[unbounded..unbounded + w[g + 17] as usize].to_vec();
        // Сначала мелкая сетка (слово 19), потом крупная.
        let fine = w[g + 19] as usize;
        let found = (fine != 0)
            .then(|| cell_in(fine).map(|c| (fine, c)))
            .flatten()
            .or_else(|| cell_in(g).map(|c| (g, c)));
        let best = if let Some((h, c)) = found {
            let c = w[h + 14] as usize + c * 2;
            let (start, count) = (w[c] as usize, (w[c + 1] & 0xffff) as usize);
            list.extend(&w[start..start + count]);
            f(h + 7).max((w[c + 1] >> 16) as f32 * 0.001)
        } else {
            let lo = Vec3::new(f(g + 8), f(g + 9), f(g + 10));
            let hi = Vec3::new(f(g + 11), f(g + 12), f(g + 13));
            (p - p.clamp(lo, hi)).length()
        };
        (best, list)
    };
    for k in 0..2000 {
        let s = k as f32;
        let p = grid.origin - 2.0
            + Vec3::new((s * 0.37).fract(), (s * 0.61).fract(), (s * 0.83).fract())
                * (grid.cell * Vec3::from(grid.dims.map(|d| d as f32)) + 4.0);
        let (start, list) = from_words(p);
        let mut best = start;
        if let Some(f) = grid.field {
            assert!(!list.contains(&f), "поле уровня не в списках");
            best = best.min(objects[f as usize].distance(p).0);
        }
        for &i in &list {
            best = best.min(objects[i as usize].distance(p).0);
        }
        let mirror = grid.near(objects, p, 1e9).0;
        assert!(
            (best - mirror).abs() < 1e-5,
            "{p}: слова {best}, зеркало {mirror}"
        );
    }
}
