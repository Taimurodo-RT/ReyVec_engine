//! Вид уровня 3D: поле слоя, тени, края, лучи.

use super::*;

/// Перепекание поля на месте (7.18г) на видеокарте: поле испеклось по кадру до
/// правки, потом из уровня убрали неподвижную фигуру — кадр перепекает кусок вокруг
/// неё и грузит его в картинки поля до лучей. Картинка — та же, что у SDF и у поля,
/// испечённого целиком уже без неё; без ошибок проверки Vulkan.
#[test]
#[ignore = "нужен драйвер Vulkan"]
fn level_field_patch_matches_full_bake() {
    let options = GpuOptions {
        validation: true,
        gpu: None,
    };
    let scene = HeadlessScene {
        width: 640,
        height: 360,
        time: 1.0,
        shader_error: false,
        scene: DemoScene::File,
        msaa: Msaa::X4,
        perceptual_edges: false,
        fill: reyvec_gpu::FillMode::Triangles,
        zoom: false,
        files: reyvec_gpu::UserFiles::default(),
    };
    let play = HeadlessPlay {
        start: Some([-0.6, -0.5]),
        ..Default::default()
    };
    let errors = validation_error_count();
    LEVEL_VIEW.set(true);
    LEVEL_EDIT.set(Some(remove_still_near_table));
    let sdf = render_headless_play(&options, &scene, Some(&play));
    LEVEL_RENDER.set(reyvec_gpu::LevelRender::Field);
    let whole = render_headless_play(&options, &scene, Some(&play));
    LEVEL_WARM.set(true);
    let patched = render_headless_play(&options, &scene, Some(&play));
    LEVEL_WARM.set(false);
    LEVEL_EDIT.set(None);
    let unedited = render_headless_play(&options, &scene, Some(&play));
    LEVEL_RENDER.set(reyvec_gpu::LevelRender::Sdf);
    LEVEL_VIEW.set(false);
    // Убранная фигура видна в кадре: иначе одинаковые картинки ничего не доказывают
    // (без загрузки куска она осталась бы в картинке поля).
    let unedited = unedited.expect("кадр без правки");
    let (changed, _, _) = image_diff(&unedited.image, &patched.as_ref().expect("кадр").image);
    assert!(
        changed > 200,
        "убранная фигура не видна: {changed} пикселей"
    );
    let (sdf, whole, patched) = (
        sdf.expect("кадр SDF"),
        whole.expect("кадр с полем целиком"),
        patched.expect("кадр с перепечённым полем"),
    );
    assert_eq!(validation_error_count(), errors, "ошибки валидации Vulkan");
    eprintln!("поле по кускам: {:?}", patched.level_field);
    let reyvec_gpu::LevelFieldStatus::Ready {
        patched: Some(p), ..
    } = patched.level_field
    else {
        panic!("поле не перепеклось на месте: {:?}", patched.level_field);
    };
    assert!(p.pieces >= 1 && p.points > 0, "{p:?}");
    let pixels = (sdf.image.width * sdf.image.height) as usize;
    let (changed, worst, mean) = image_diff(&whole.image, &patched.image);
    eprintln!(
        "по кускам против целиком: {changed} пикселей, наибольшая {worst}, средняя {mean:.3}"
    );
    assert!(
        changed * 1000 <= pixels,
        "по кускам и целиком — одна картинка"
    );
    let (changed, worst, mean) = image_diff(&sdf.image, &patched.image);
    eprintln!("по кускам против SDF: {changed} пикселей, наибольшая {worst}, средняя {mean:.2}");
    assert!(
        changed * 1000 <= pixels * 25 && mean < 1.0,
        "по кускам — та же картинка, что у SDF"
    );
}

/// 2.5D-вид уровня (7.9): встроенный уровень из файла рисуется объёмом — кадр не
/// пустой и не плоский (много разных цветов), без ошибок валидации.
#[test]
#[ignore = "нужен драйвер Vulkan"]
fn level_view_draws_volume() {
    let options = GpuOptions {
        validation: true,
        gpu: None,
    };
    let scene = HeadlessScene {
        width: 640,
        height: 360,
        time: 1.0,
        shader_error: false,
        scene: DemoScene::File,
        msaa: Msaa::X4,
        perceptual_edges: false,
        fill: reyvec_gpu::FillMode::Triangles,
        zoom: false,
        files: reyvec_gpu::UserFiles::default(),
    };
    // Комната, подъёмник в коридоре и склон в конце.
    let plays = [
        ("room", 1.0, [-0.6, -0.5]),
        ("lift", 3.0, [9.6, 0.6]),
        ("slope", 1.0, [14.2, 0.2]),
        // У левой стены (7.18в): левая треть вида — за краем уровня и за сеткой поля
        // уровня; там не должно появиться стены, которой нет.
        ("left", 1.0, [-1.75, 0.0]),
    ];
    for (name, time, start) in plays {
        let scene = HeadlessScene {
            time,
            ..scene.clone()
        };
        let play = HeadlessPlay {
            start: Some(start),
            ..Default::default()
        };
        let flat = render_headless_play(&options, &scene, Some(&play)).expect("плоский кадр");
        LEVEL_VIEW.set(true);
        let volume = render_headless_play(&options, &scene, Some(&play));
        LEVEL_RENDER.set(reyvec_gpu::LevelRender::Triangles);
        let triangles = render_headless_play(&options, &scene, Some(&play));
        LEVEL_RENDER.set(reyvec_gpu::LevelRender::Field);
        let field = render_headless_play(&options, &scene, Some(&play));
        LEVEL_RENDER.set(reyvec_gpu::LevelRender::Sdf);
        LEVEL_VIEW.set(false);
        let volume = volume.expect("объёмный кадр");
        let triangles = triangles.expect("объёмный кадр треугольниками");
        let field = field.expect("объёмный кадр с полем уровня");
        assert_eq!(validation_error_count(), 0, "ошибки валидации Vulkan");
        // Поле уровня (7.18в): готово с первого кадра (без потока загрузки печётся в
        // кадре), неподвижное в нём, подвижное формами, и картинка та же, что у SDF.
        eprintln!("{name}: поле уровня {:?}", field.level_field);
        let reyvec_gpu::LevelFieldStatus::Ready {
            plates,
            solids,
            shapes,
            ..
        } = field.level_field
        else {
            panic!("{name}: поле уровня не готово: {:?}", field.level_field);
        };
        assert!(
            plates > 50 && solids > 20 && shapes > 0,
            "{name}: {:?}",
            field.level_field
        );
        let field_stats = field.space_stats.expect("счётчики кадра с полем");
        eprintln!("{name}: счётчики с полем {field_stats:?}");
        assert!(
            field_stats.objects < stats_objects(&volume),
            "{name}: с полем объектов не меньше"
        );
        let (changed, worst, mean) = image_diff(&volume.image, &field.image);
        let pixels = (field.image.width * field.image.height) as usize;
        eprintln!(
            "{name}: поле против SDF: отличается {changed} пикселей из {pixels}, \
             наибольшая {worst}, средняя {mean:.2}"
        );
        if let Some(t) = &field.gpu_timings {
            eprintln!("{name}, поле: {}", t.describe());
        }
        // Неподвижные стопки в поле — в одной плоскости, а не через 2 мм: отличия в
        // пиксель по краям деталей (корешки книг, картинка на полке) и полутени в
        // пределах нескольких ступеней.
        let field_same = changed * 1000 <= pixels * 25 && mean < 1.0;
        // Счётчики панели (7.18б): плоский кадр их не имеет, объёмный — имеет, с
        // объектами, без переполнения и с прочитанным с видеокарты числом краёв.
        assert!(
            flat.space_stats.is_none(),
            "{name}: у плоского кадра нет счётчиков 3D"
        );
        let stats = volume.space_stats.expect("счётчики объёмного кадра");
        eprintln!("{name}: счётчики {stats:?}");
        assert!(stats.objects > 0 && stats.words > 0, "{name}: {stats:?}");
        assert_eq!(stats.dropped, 0, "{name}: {stats:?}");
        assert_eq!(stats.overflow, None, "{name}: {stats:?}");
        assert!(
            stats.edge_pixels.is_some_and(|n| n > 0 && n < stats.pixels),
            "{name}: пиксели края {:?} из {}",
            stats.edge_pixels,
            stats.pixels
        );
        // Треугольники рисуют тот же уровень: картинка близка к формам SDF (отличия —
        // тени и углы, у краёв фигур).
        let (_, _, mean) = image_diff(&volume.image, &triangles.image);
        eprintln!("{name}: треугольники против SDF, средняя разница {mean:.1}");
        // Время проходов (на lavapipe — только для сравнения двух способов).
        for (kind, f) in [("SDF", &volume), ("треугольники", &triangles)] {
            if let Some(t) = &f.gpu_timings {
                eprintln!("{name}, {kind}: {}", t.describe());
            }
        }
        assert!(
            mean < 20.0,
            "{name}: треугольники не похожи на SDF ({mean:.1})"
        );
        if let Ok(dir) = std::env::var("PPM_DIR") {
            for (kind, f) in [
                ("flat", &flat),
                ("volume", &volume),
                ("triangles", &triangles),
                ("field", &field),
            ] {
                let mut out = format!("P6 {} {} 255\n", f.image.width, f.image.height).into_bytes();
                for px in f.image.rgba.chunks(4) {
                    out.extend_from_slice(&px[..3]);
                }
                std::fs::write(format!("{dir}/level-{name}-{kind}.ppm"), out).expect("ppm");
            }
        }
        assert!(
            field_same,
            "{name}: поле рисует не то, что SDF (снимки — PPM_DIR=папка)"
        );
        let (changed, _, mean) = image_diff(&flat.image, &volume.image);
        let mut colors = std::collections::HashSet::new();
        for px in volume.image.rgba.chunks(4) {
            colors.insert([px[0] >> 3, px[1] >> 3, px[2] >> 3]);
        }
        eprintln!(
            "{name}: отличается {changed} пикселей, средняя {mean:.1}, цветов {}",
            colors.len()
        );
        assert!(mean > 5.0, "{name}: объёмный кадр такой же, как плоский");
        assert!(colors.len() > 100, "{name}: мало цветов: {}", colors.len());
    }
}

/// Тени от карт ламп (7.18е): в 2.5D-виде треугольниками карты дают тень, без ошибок
/// Vulkan, и там, где они затеняют гладкую без них картинку, нет грубых скачков между
/// соседними точками. Прежние ступени полутени этот тест НЕ отличает: при 640×360 они
/// мельче его порога, и прежний фильтр его тоже проходит. Их смотреть глазом на снимках
/// с картами и без (PPM_DIR=папка).
#[test]
#[ignore = "нужен драйвер Vulkan"]
fn level_view_map_shadows() {
    let options = GpuOptions {
        validation: true,
        gpu: None,
    };
    let mut jumps = 0usize;
    let mut pairs = 0usize;
    // Комната (висячая лампа и шар-светильник) в двух фазах качания лампы и у левой стены.
    for (time, start) in [
        (1.0, [-0.6, -0.5]),
        (0.8, [-0.6, -0.5]),
        (1.0, [-1.75, 0.0]),
    ] {
        let scene = HeadlessScene {
            width: 640,
            height: 360,
            time,
            shader_error: false,
            scene: DemoScene::File,
            msaa: Msaa::X4,
            perceptual_edges: false,
            fill: reyvec_gpu::FillMode::Triangles,
            zoom: false,
            files: reyvec_gpu::UserFiles::default(),
        };
        let play = HeadlessPlay {
            start: Some(start),
            level: Some(reyvec_gpu::LevelRender::Triangles),
            ..Default::default()
        };
        let maps = render_headless_play(&options, &scene, Some(&play)).expect("кадр");
        NO_SHADOW_MAPS.set(true);
        let bare = render_headless_play(&options, &scene, Some(&play));
        NO_SHADOW_MAPS.set(false);
        let bare = bare.expect("кадр без карт");
        assert_eq!(validation_error_count(), 0, "ошибки валидации Vulkan");
        let (w, h) = (maps.image.width as usize, maps.image.height as usize);
        let at = |img: &HeadlessImage, x: usize, y: usize| {
            let i = (y * w + x) * 4;
            img.image.rgba[i..i + 3]
                .iter()
                .map(|&v| i32::from(v))
                .sum::<i32>()
        };
        // Точка тени карт: без карт ярче, и без карт вокруг гладко (не край формы).
        let shaded = |x: usize, y: usize| {
            let b = at(&bare, x, y);
            b - at(&maps, x, y) > 12
                && (x + 1 >= w || (at(&bare, x + 1, y) - b).abs() <= 6)
                && (y + 1 >= h || (at(&bare, x, y + 1) - b).abs() <= 6)
        };
        let (mut j, mut n) = (0, 0);
        for y in 0..h - 1 {
            for x in 0..w - 1 {
                if !shaded(x, y) {
                    continue;
                }
                for (nx, ny) in [(x + 1, y), (x, y + 1)] {
                    if shaded(nx, ny) {
                        n += 1;
                        if (at(&maps, nx, ny) - at(&maps, x, y)).abs() >= 24 {
                            j += 1;
                        }
                    }
                }
            }
        }
        eprintln!("время {time}, {start:?}: скачков {j} из {n} пар в тени карт");
        if let Ok(dir) = std::env::var("PPM_DIR") {
            for (kind, f) in [("maps", &maps), ("bare", &bare)] {
                let mut out = format!("P6 {w} {h} 255\n").into_bytes();
                for px in f.image.rgba.chunks(4) {
                    out.extend_from_slice(&px[..3]);
                }
                std::fs::write(
                    format!("{dir}/penumbra-{time}-{}-{kind}.ppm", start[0]),
                    out,
                )
                .expect("ppm");
            }
        }
        jumps += j;
        pairs += n;
    }
    assert!(pairs > 2000, "тени карт почти нет: {pairs} пар");
    assert!(
        jumps * 1000 <= pairs * 5,
        "полутень карт ступенями: {jumps} скачков из {pairs} пар"
    );
}

/// Ровные края призм (7.18е2): в 2.5D-виде треугольниками лучи краёв берут свои образцы
/// MSAA картинки полигонов. Картинка меняется только у краёв (доля точек мала), и у
/// краёв она ближе к SDF (там края форм сглажены теми же лучами), чем без образцов —
/// и в полном разрешении 3D (четыре луча), и в половинном (два).
#[test]
#[ignore = "нужен драйвер Vulkan"]
fn level_view_triangle_edges() {
    let options = GpuOptions {
        validation: true,
        gpu: None,
    };
    let scene = HeadlessScene {
        width: 640,
        height: 360,
        time: 1.0,
        shader_error: false,
        scene: DemoScene::File,
        msaa: Msaa::X4,
        perceptual_edges: false,
        fill: reyvec_gpu::FillMode::Triangles,
        zoom: false,
        files: reyvec_gpu::UserFiles::default(),
    };
    for scale in [reyvec_gpu::SpaceScale::Full, reyvec_gpu::SpaceScale::Half] {
        SPACE_SCALE.set(scale);
        let frame = |render, no_msaa: bool| {
            NO_MESH_MSAA.set(no_msaa);
            let play = HeadlessPlay {
                start: Some([-0.6, -0.5]),
                level: Some(render),
                ..Default::default()
            };
            let f = render_headless_play(&options, &scene, Some(&play));
            NO_MESH_MSAA.set(false);
            f.expect("кадр")
        };
        let sdf = frame(reyvec_gpu::LevelRender::Sdf, false);
        let before = frame(reyvec_gpu::LevelRender::Triangles, true);
        let after = frame(reyvec_gpu::LevelRender::Triangles, false);
        SPACE_SCALE.set(reyvec_gpu::SpaceScale::Full);
        assert_eq!(validation_error_count(), 0, "ошибки валидации Vulkan");
        let counts = MESH_COUNTS.get();
        assert!(
            counts & (2 | 4) != 0,
            "видеокарта теста не умеет образцы для полигонов: {counts:?}"
        );
        let (w, h) = (sdf.image.width as usize, sdf.image.height as usize);
        let px = |f: &HeadlessImage, x: usize, y: usize| {
            let i = (y * w + x) * 4;
            [0, 1, 2].map(|c| i32::from(f.image.rgba[i + c]))
        };
        let differ =
            |a: [i32; 3], b: [i32; 3]| a.iter().zip(b).map(|(x, y)| (x - y).abs()).sum::<i32>();
        // Края SDF-картинки: соседи заметно отличаются.
        let (mut edges, mut far_before, mut far_after, mut changed) = (0, 0i64, 0i64, 0);
        for y in 1..h - 1 {
            for x in 1..w - 1 {
                let c = px(&sdf, x, y);
                let edge = [(x + 1, y), (x - 1, y), (x, y + 1), (x, y - 1)]
                    .iter()
                    .any(|&(nx, ny)| differ(c, px(&sdf, nx, ny)) > 60);
                if differ(px(&before, x, y), px(&after, x, y)) > 6 {
                    changed += 1;
                }
                if edge {
                    edges += 1;
                    far_before += i64::from(differ(c, px(&before, x, y)));
                    far_after += i64::from(differ(c, px(&after, x, y)));
                }
            }
        }
        let pixels = w * h;
        eprintln!(
            "{scale:?}: образцы {counts:?}; изменилось {changed} точек из {pixels}; \
             у {edges} точек краёв разница с SDF {far_before} → {far_after}"
        );
        if let Ok(dir) = std::env::var("PPM_DIR") {
            for (kind, f) in [("sdf", &sdf), ("before", &before), ("after", &after)] {
                let mut out = format!("P6 {w} {h} 255\n").into_bytes();
                for p in f.image.rgba.chunks(4) {
                    out.extend_from_slice(&p[..3]);
                }
                std::fs::write(format!("{dir}/edges-{scale:?}-{kind}.ppm"), out).expect("ppm");
            }
        }
        assert!(
            changed * 1000 >= pixels * 3 && changed * 10 <= pixels,
            "{scale:?}: изменилось {changed} точек из {pixels} — не только края"
        );
        assert!(
            far_after < far_before,
            "{scale:?}: края призм не ближе к SDF: {far_before} → {far_after}"
        );
    }
}

/// Щель уже пикселя между полигональными коробками с общей передней гранью (7.18е2,
/// находка ревью): луч середины пикселя берёт ближайший накрытый образец и щель не
/// видит, соседи по буферу геометрии одинаковы. Поиск краёв ставит такие пиксели в
/// список по расхождению образцов (`mesh_mixed`), и лучи края показывают щель по
/// доле накрытия. Три щели шириной 0,4 пикселя с разным сдвигом внутри пикселя;
/// без образцов MSAA видна только та, что накрывает середину пикселя. Сравнение — с
/// кадром, где вместо четырёх коробок одна сплошная.
#[test]
#[ignore = "нужен драйвер Vulkan"]
fn mesh_slit_thinner_than_a_pixel_stays_visible() {
    let options = GpuOptions {
        validation: true,
        gpu: None,
    };
    // Пиксель на передней грани (z 0,01, глаз на z 10, обзор 60°, высота 360). Коробки
    // тонкие: их боковые грани в щелях видны сбоку меньше чем на 0,05 пикселя.
    let p = 2.0 * 9.99 * (30f64).to_radians().tan() / 360.0;
    let edge = |k: f64| (k - 320.0) * p;
    let slits = [(300.0, 0.05), (320.0, 0.3), (340.0, 0.55)].map(|(k, phase)| {
        let left = edge(k) + phase * p;
        (left, left + 0.4 * p)
    });
    let block = |name: &str, from: f64, to: f64| {
        format!(
            "(name: \"{name}\", material: \"белый\", at: ({:.6}, 0.0, 0.0), \
             mesh: Block(size: ({:.6}, 3.0, 0.02))),",
            (from + to) / 2.0,
            to - from
        )
    };
    let scene_text = |split: bool| {
        let mut meshes = String::from(
            "(name: \"фон\", material: \"чёрный\", at: (0.0, 0.0, -3.0), \
             mesh: Block(size: (30.0, 30.0, 0.2))),",
        );
        if split {
            let mut from = -4.0;
            for (i, (l, r)) in slits.iter().enumerate() {
                meshes += &block(&format!("коробка {i}"), from, *l);
                from = *r;
            }
            meshes += &block("коробка 3", from, 4.0);
        } else {
            meshes += &block("сплошная", -4.0, 4.0);
        }
        format!(
            r#"(
format: "reyvec-space",
version: 1,
camera: Some((eye: (0.0, 0.0, 10.0), look_at: (0.0, 0.0, 0.0))),
materials: [
    (name: "белый", color: (0.9, 0.9, 0.9)),
    (name: "чёрный", color: (0.02, 0.02, 0.02)),
],
lamps: [
    (at: (0.0, 1.0, 6.0), color: (1.0, 1.0, 1.0), power: 30.0, range: 20.0, bulb: 0.05),
],
objects: [],
meshes: [{meshes}],
)"#
        )
    };
    let frame = |split: bool, no_msaa: bool| {
        NO_MESH_MSAA.set(no_msaa);
        let scene = HeadlessScene {
            width: 640,
            height: 360,
            time: 1.0,
            shader_error: false,
            scene: DemoScene::Space,
            msaa: Msaa::X4,
            perceptual_edges: false,
            fill: reyvec_gpu::FillMode::default(),
            zoom: false,
            files: reyvec_gpu::UserFiles {
                space: Some(scene_text(split).into()),
                ..Default::default()
            },
        };
        let f = render_headless(&options, &scene);
        NO_MESH_MSAA.set(false);
        f.expect("кадр")
    };
    let errors = validation_error_count();
    let whole = frame(false, false);
    let split = frame(true, false);
    let split_one = frame(true, true);
    assert_eq!(validation_error_count(), errors, "ошибки валидации Vulkan");
    // Сдвиги щелей подобраны под стандартные места 4 образцов.
    let counts = MESH_COUNTS.get();
    assert!(
        counts & 4 != 0,
        "видеокарта теста не умеет 4 образца для полигонов: {counts:?}"
    );
    // Насколько щели темнее сплошной коробки, по каждому столбцу у щелей.
    let (w, h) = (whole.image.width as usize, whole.image.height as usize);
    let darker = |f: &HeadlessImage, x: usize| -> i64 {
        (h / 2 - 30..h / 2 + 30)
            .map(|y| {
                let i = (y * w + x) * 4;
                (0..3)
                    .map(|c| i64::from(whole.image.rgba[i + c]) - i64::from(f.image.rgba[i + c]))
                    .sum::<i64>()
                    .max(0)
            })
            .sum()
    };
    let mut report = Vec::new();
    for (k, _) in [(300usize, ()), (320, ()), (340, ())] {
        let ms: i64 = (k - 2..k + 3).map(|x| darker(&split, x)).sum();
        let one: i64 = (k - 2..k + 3).map(|x| darker(&split_one, x)).sum();
        report.push((k, ms, one));
    }
    eprintln!("щели (столбец, с образцами, без): {report:?}");
    if let Ok(dir) = std::env::var("PPM_DIR") {
        for (kind, f) in [("whole", &whole), ("ms", &split), ("one", &split_one)] {
            let mut out = format!("P6 {w} {h} 255\n").into_bytes();
            for px in f.image.rgba.chunks(4) {
                out.extend_from_slice(&px[..3]);
            }
            std::fs::write(format!("{dir}/slit-{kind}.ppm"), out).expect("ppm");
        }
    }
    // Полная разница одного столбца на 60 строк: сплошной белый против чёрного фона.
    let full = darker(&split_one, 320).max(darker(&split, 320));
    assert!(
        full > 60 * 300,
        "щель у середины пикселя не видна вовсе: {report:?}"
    );
    // Щель в 0,4 пикселя накрывает 1–2 образца из 4; после перевода в sRGB это около
    // пятой части столбца (на lavapipe 7 500–8 100 против 39 000; без поиска краёв по
    // образцам — меньше 120).
    for (k, ms, _) in &report {
        assert!(
            *ms * 100 >= full * 8,
            "щель у столбца {k} с образцами MSAA пропала: {report:?}"
        );
    }
}

/// Счётчики лучей (7.18д2): в 2.5D-виде «комнаты» каждый проход считает столько лучей,
/// сколько пускает, шаги и вычисления сцены сходятся между собой, поле читается только
/// там, где оно есть, а картинка с ними та же, что без них.
#[test]
#[ignore = "нужен драйвер Vulkan"]
fn level_view_counts_rays() {
    use reyvec_gpu::for_lab::{
        PASS_AO, PASS_CONE, PASS_EDGE_SHADOWS, PASS_EDGES, PASS_MARCH, PASS_SHADOWS, RAY_PASS_NAMES,
    };
    // Каждый край — 4 луча с шагами по сцене: без складок 8.2 (у складки лучи не
    // шагают), и у каждого ненадёжного — свои лучи тени (без 8.2б). Каждый тест идёт в
    // своём потоке, переключатели потом не возвращаются.
    EDGE_CREASES.set(false);
    EDGE_SHADOW_REUSE.set(false);
    let options = GpuOptions {
        validation: true,
        gpu: None,
    };
    let scene = HeadlessScene {
        width: 640,
        height: 360,
        time: 1.0,
        shader_error: false,
        scene: DemoScene::File,
        msaa: Msaa::X4,
        perceptual_edges: false,
        fill: reyvec_gpu::FillMode::Triangles,
        zoom: false,
        files: reyvec_gpu::UserFiles::default(),
    };
    let play = HeadlessPlay {
        start: Some([-0.6, -0.5]),
        ..Default::default()
    };
    LEVEL_VIEW.set(true);
    let plain = render_headless_play(&options, &scene, Some(&play));
    SPACE_COUNTERS.set(true);
    let counted = render_headless_play(&options, &scene, Some(&play));
    LEVEL_RENDER.set(reyvec_gpu::LevelRender::Field);
    let field = render_headless_play(&options, &scene, Some(&play));
    LEVEL_RENDER.set(reyvec_gpu::LevelRender::Sdf);
    SPACE_COUNTERS.set(false);
    LEVEL_VIEW.set(false);
    let plain = plain.expect("кадр без счётчиков");
    let counted = counted.expect("кадр со счётчиками");
    let field = field.expect("кадр с полем и счётчиками");
    assert_eq!(validation_error_count(), 0, "ошибки валидации Vulkan");
    assert!(
        plain.space_stats.expect("счётчики кадра").rays.is_none(),
        "без флажка лучи не считаются"
    );
    let (changed, worst, _) = image_diff(&plain.image, &counted.image);
    eprintln!("счётчики: отличается {changed} пикселей, наибольшая {worst}");
    assert_eq!(changed, 0, "со счётчиками картинка та же");
    for (name, image) in [("SDF", &counted), ("поле", &field)] {
        let stats = image.space_stats.expect("счётчики кадра");
        let rays = stats.rays.expect("лучи посчитаны");
        for (pass, c) in rays.iter().enumerate() {
            eprintln!("{name}, {}: {c:?}", RAY_PASS_NAMES[pass]);
            assert!(
                c.forms <= c.objects,
                "{name}, {}: {c:?}",
                RAY_PASS_NAMES[pass]
            );
            assert!(
                c.normal <= c.scene,
                "{name}, {}: {c:?}",
                RAY_PASS_NAMES[pass]
            );
            assert!(
                c.objects <= c.scene * u64::from(stats.objects),
                "{name}, {}: {c:?}",
                RAY_PASS_NAMES[pass]
            );
            if name == "SDF" {
                assert_eq!((c.field, c.material), (0, 0), "{name}: поля нет");
            }
        }
        let pixels = u64::from(stats.pixels);
        let (w, h) = (u64::from(scene.width), u64::from(scene.height));
        assert_eq!(rays[PASS_MARCH].rays, pixels, "{name}: луч на пиксель");
        assert_eq!(
            rays[PASS_CONE].rays,
            w.div_ceil(8) * h.div_ceil(8),
            "{name}: конус на квадрат 8×8"
        );
        let march = rays[PASS_MARCH];
        assert!(march.steps >= march.rays, "{name}: {march:?}");
        assert_eq!(march.normal % 4, 0, "{name}: нормаль — 4 вычисления");
        assert!(march.normal <= 4 * march.rays, "{name}: {march:?}");
        let ao = rays[PASS_AO];
        assert!(ao.rays > 0 && ao.rays <= w * h / 4, "{name}: {ao:?}");
        assert_eq!(ao.steps, 11 * ao.rays, "{name}: 11 проб на точку");
        let shadows = rays[PASS_SHADOWS];
        assert!(
            shadows.rays > 0 && shadows.rays <= 2 * w * h / 4,
            "{name}: {shadows:?}"
        );
        let edge_pixels = u64::from(stats.edge_pixels.expect("края посчитаны"));
        assert_eq!(
            rays[PASS_EDGES].rays,
            4 * edge_pixels,
            "{name}: 4 луча на край"
        );
        assert!(rays[PASS_EDGE_SHADOWS].rays > 0, "{name}");
        // Два списка краёв (7.19а): лучи тени — только у ненадёжных, не больше одного
        // на долю света (солнце, углы, две лампы).
        let unreliable = u64::from(stats.edge_unreliable.expect("края посчитаны"));
        assert!(
            unreliable > 0 && unreliable < edge_pixels,
            "{name}: ненадёжных {unreliable} из {edge_pixels}"
        );
        // Угол (1 луч) у каждого ненадёжного пикселя точно, у остальных долей — если
        // есть солнце и лампы.
        assert!(
            rays[PASS_EDGE_SHADOWS].rays >= unreliable
                && rays[PASS_EDGE_SHADOWS].rays <= 4 * unreliable,
            "{name}: {:?}, ненадёжных {unreliable}",
            rays[PASS_EDGE_SHADOWS]
        );
        // Края по причине (8.11а): каждый пиксель края — ровно одна причина.
        let kinds = stats.edge_kinds.expect("края по причине посчитаны");
        eprintln!("{name}, края: {kinds:?}");
        assert_edge_kinds(&kinds, edge_pixels, name);
        if let Some(t) = &image.gpu_timings {
            eprintln!("{name} со счётчиками: {}", t.describe());
        }
    }
    let rays = field.space_stats.and_then(|s| s.rays).expect("лучи");
    assert!(rays[PASS_MARCH].field > 0, "поле читается");
}

/// Края завода по причине (8.11а): какие края цеха в большинстве и сколько из них
/// почти не видно. Числа — события, а не время: на любой видеокарте при том же
/// размере кадра те же. Печатает долю каждой причины для выбора следующих шагов.
#[test]
#[ignore = "нужен драйвер Vulkan"]
fn factory_edges_by_reason() {
    let options = GpuOptions {
        validation: true,
        gpu: None,
    };
    let errors = validation_error_count();
    let scene = HeadlessScene {
        width: 960,
        height: 540,
        time: 1.0,
        shader_error: false,
        scene: DemoScene::Space,
        msaa: Msaa::X4,
        perceptual_edges: false,
        fill: reyvec_gpu::FillMode::default(),
        zoom: false,
        files: reyvec_gpu::UserFiles {
            space: Some(include_str!("../../../../scenes/3d/factory.rspace").into()),
            space_dir: Some(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenes/3d").into()),
            ..Default::default()
        },
    };
    let plain = render_headless(&options, &scene).expect("кадр");
    SPACE_COUNTERS.set(true);
    let counted = render_headless(&options, &scene);
    SPACE_COUNTERS.set(false);
    let counted = counted.expect("кадр со счётчиками");
    assert_eq!(validation_error_count(), errors, "ошибки валидации Vulkan");
    let (changed, _, _) = image_diff(&plain.image, &counted.image);
    assert_eq!(changed, 0, "со счётчиками картинка та же");
    let stats = counted.space_stats.expect("числа сцены 3D");
    let edge_pixels = u64::from(stats.edge_pixels.expect("края посчитаны"));
    let k = stats.edge_kinds.expect("края по причине");
    let share = |n: u64| n as f64 * 100.0 / k.pixels.max(1) as f64;
    eprintln!(
        "завод {}×{}: краёв {} ({:.1} % кадра); модели {:.1} %, небо {:.1} %, материал \
         {:.1} %, нормаль {:.1} %, глубина {:.1} %; почти не видно: ≤2/255 {:.1} %, \
         ≤8/255 {:.1} %",
        scene.width,
        scene.height,
        k.pixels,
        k.pixels as f64 * 100.0 / f64::from(stats.pixels),
        share(k.mesh),
        share(k.sky),
        share(k.material),
        share(k.normal),
        share(k.depth),
        share(k.faint2),
        share(k.faint8),
    );
    assert_edge_kinds(&k, edge_pixels, "завод");
    assert!(k.pixels > 1000, "{k:?}");
    if let Some(rays) = stats.rays {
        for (pass, c) in rays.iter().enumerate() {
            let per = |a: u64| a as f64 / c.rays.max(1) as f64;
            eprintln!(
                "завод, {}: лучей {}, шаг/луч {:.1}, сцена/луч {:.1}, объект/сцена {:.2}, форма/сцена {:.2}",
                reyvec_gpu::RAY_PASS_NAMES[pass],
                c.rays,
                per(c.steps),
                per(c.scene),
                c.objects as f64 / c.scene.max(1) as f64,
                c.forms as f64 / c.scene.max(1) as f64,
            );
        }
    }
    eprintln!("ненадёжных краёв {:?}", stats.edge_unreliable);
    assert_eq!(
        stats.edge_pairs,
        Some(0),
        "без опыта 8.11б — четыре луча у всех"
    );

    // «Края: два луча вдали» (8.11б) с разными порогами (метров при высоте 1080): чем
    // больше порог, тем меньше краёв с двумя лучами; лучей краёв меньше, картинка
    // отличается только на этих краях. С порогом по умолчанию — часть краёв, не все.
    // Замер 960×540 (порог при этой высоте вдвое больше): 2.5 см — 77 % краёв с
    // двумя лучами, 5 см — 13 %, 10 см и больше — ни одного.
    let edge_rays = |s: &reyvec_gpu::SpaceStats| s.rays.map(|r| r[4].rays);
    let mut last = u64::MAX;
    for meters in [0.025, reyvec_gpu::for_lab::EDGE_FAR_METERS, 0.1] {
        EDGE_FAR.set(meters);
        SPACE_COUNTERS.set(true);
        let far = render_headless(&options, &scene);
        SPACE_COUNTERS.set(false);
        EDGE_FAR.set(0.0);
        let far = far.expect("кадр с двумя лучами вдали");
        assert_eq!(validation_error_count(), errors, "ошибки валидации Vulkan");
        let far_stats = far.space_stats.expect("числа сцены 3D");
        let pairs = u64::from(far_stats.edge_pairs.expect("края посчитаны"));
        assert_eq!(far_stats.edge_pixels, stats.edge_pixels, "те же края");
        let (changed, worst, mean) = image_diff(&plain.image, &far.image);
        eprintln!(
            "два луча дальше {meters} м: {pairs} из {edge_pixels} краёв, лучей краёв \
             {:?} → {:?}; картинка: отличается {changed} пикселей, худшее {worst}, \
             среднее {mean:.4}",
            edge_rays(&stats),
            edge_rays(&far_stats),
        );
        assert!(pairs <= last, "{pairs} > {last}");
        if meters == reyvec_gpu::for_lab::EDGE_FAR_METERS {
            assert!(pairs > 0 && pairs < edge_pixels, "{pairs} из {edge_pixels}");
        }
        last = pairs;
        assert!(changed as u64 <= pairs, "{changed} > {pairs}");
        if let (Some(a), Some(b)) = (edge_rays(&stats), edge_rays(&far_stats)) {
            assert!(pairs == 0 || b < a, "{a} → {b}");
        }
    }
}

/// Поле уровня до перебора объектов (7.18д3): та же картинка до байта и те же шаги и
/// вычисления сцены, что у поля в общем переборе; объектов и форм меньше ровно на
/// чтения поля, материал первого слоя читается только в точках попадания.
#[test]
#[ignore = "нужен драйвер Vulkan"]
fn level_field_apart_same_picture() {
    use reyvec_gpu::for_lab::{PASS_EDGES, PASS_MARCH, RAY_PASS_NAMES};
    let options = GpuOptions {
        validation: true,
        gpu: None,
    };
    let scene = HeadlessScene {
        width: 640,
        height: 360,
        time: 1.0,
        shader_error: false,
        scene: DemoScene::File,
        msaa: Msaa::X4,
        perceptual_edges: false,
        fill: reyvec_gpu::FillMode::Triangles,
        zoom: false,
        files: reyvec_gpu::UserFiles::default(),
    };
    // Комната (точка теста уровня), у стола и у полки.
    for start in [[-0.6, -0.5], [0.0, -0.6], [0.4, -0.5]] {
        let play = HeadlessPlay {
            start: Some(start),
            ..Default::default()
        };
        LEVEL_VIEW.set(true);
        LEVEL_RENDER.set(reyvec_gpu::LevelRender::Field);
        let mut frames = Vec::new();
        for (in_loop, counted) in [(true, false), (false, false), (true, true), (false, true)] {
            LEVEL_FIELD_IN_LOOP.set(in_loop);
            SPACE_COUNTERS.set(counted);
            frames.push(render_headless_play(&options, &scene, Some(&play)));
        }
        LEVEL_FIELD_IN_LOOP.set(false);
        SPACE_COUNTERS.set(false);
        LEVEL_RENDER.set(reyvec_gpu::LevelRender::Sdf);
        LEVEL_VIEW.set(false);
        let frames: Vec<HeadlessImage> = frames.into_iter().map(|f| f.expect("кадр")).collect();
        assert_eq!(validation_error_count(), 0, "ошибки валидации Vulkan");
        for (k, what) in [(0, "в переборе"), (1, "до перебора")] {
            if let Some(t) = &frames[k].gpu_timings {
                eprintln!("{start:?}, поле {what}: {}", t.describe());
            }
        }
        for (a, b, what) in [(0, 1, "без счётчиков"), (2, 3, "со счётчиками")]
        {
            assert!(
                frames[a].image.rgba == frames[b].image.rgba,
                "{start:?} {what}: картинка та же до байта"
            );
        }
        let old = frames[2].space_stats.and_then(|s| s.rays).expect("лучи");
        let new = frames[3].space_stats.and_then(|s| s.rays).expect("лучи");
        for (pass, name) in RAY_PASS_NAMES.iter().enumerate() {
            let (o, n) = (old[pass], new[pass]);
            eprintln!("{start:?} {name}: было {o:?}");
            eprintln!("{start:?} {name}: стало {n:?}");
            assert_eq!(
                (o.rays, o.steps, o.scene, o.normal, o.field),
                (n.rays, n.steps, n.scene, n.normal, n.field),
                "{name}"
            );
            assert!(o.field > 0, "{name}: поле читается");
            assert_eq!(n.objects, o.objects - o.field, "{name}");
            assert_eq!(n.forms, o.forms - o.field, "{name}");
            if pass == PASS_MARCH || pass == PASS_EDGES {
                // Не больше одного чтения на попадание (нормаль — 4 вычисления).
                assert!(n.material <= n.normal / 4, "{name}: {n:?}");
            } else {
                assert_eq!(n.material, 0, "{name}: материал только в попадании");
            }
        }
    }
}

/// Нормаль одним ближайшим объектом (7.18д5): та же картинка до байта, те же края, лучи,
/// шаги и вычисления сцены, что у нормали по всей сцене; объектов и форм в
/// реймарчинге и краях меньше — и у SDF, и у поля.
#[test]
#[ignore = "нужен драйвер Vulkan"]
fn level_view_normal_shortcut_is_exact() {
    use reyvec_gpu::for_lab::{PASS_EDGES, PASS_MARCH, RAY_PASS_NAMES};
    // Сравнение лучей краёв с прежним способом нормали — на одном и том же наборе лучей
    // с шагами: без складок 8.2.
    EDGE_CREASES.set(false);
    let options = GpuOptions {
        validation: true,
        gpu: None,
    };
    let scene = HeadlessScene {
        width: 640,
        height: 360,
        time: 1.0,
        shader_error: false,
        scene: DemoScene::File,
        msaa: Msaa::X4,
        perceptual_edges: false,
        fill: reyvec_gpu::FillMode::Triangles,
        zoom: false,
        files: reyvec_gpu::UserFiles::default(),
    };
    let starts = [[-0.6, -0.5], [0.4, -0.5]];
    for render in [reyvec_gpu::LevelRender::Sdf, reyvec_gpu::LevelRender::Field] {
        for start in starts {
            let play = HeadlessPlay {
                start: Some(start),
                ..Default::default()
            };
            LEVEL_VIEW.set(true);
            LEVEL_RENDER.set(render);
            let mut frames = Vec::new();
            for (full, counted) in [(true, false), (false, false), (true, true), (false, true)] {
                FULL_NORMAL.set(full);
                SPACE_COUNTERS.set(counted);
                frames.push(render_headless_play(&options, &scene, Some(&play)));
            }
            FULL_NORMAL.set(false);
            SPACE_COUNTERS.set(false);
            LEVEL_RENDER.set(reyvec_gpu::LevelRender::Sdf);
            LEVEL_VIEW.set(false);
            let frames: Vec<HeadlessImage> = frames.into_iter().map(|f| f.expect("кадр")).collect();
            assert_eq!(validation_error_count(), 0, "ошибки валидации Vulkan");
            let what = format!("{render:?} {start:?}");
            for (k, how) in [(0, "по всей сцене"), (1, "одним объектом")] {
                if let Some(t) = &frames[k].gpu_timings {
                    eprintln!("{what}, нормаль {how}: {}", t.describe());
                }
            }
            for (a, b) in [(0, 1), (2, 3)] {
                assert!(
                    frames[a].image.rgba == frames[b].image.rgba,
                    "{what}: картинка та же до байта"
                );
                let edges = |f: &HeadlessImage| f.space_stats.and_then(|s| s.edge_pixels);
                assert_eq!(edges(&frames[a]), edges(&frames[b]), "{what}: те же края");
            }
            let old = frames[2].space_stats.and_then(|s| s.rays).expect("лучи");
            let new = frames[3].space_stats.and_then(|s| s.rays).expect("лучи");
            for (pass, name) in RAY_PASS_NAMES.iter().enumerate() {
                let (o, n) = (old[pass], new[pass]);
                assert_eq!(
                    (o.rays, o.steps, o.scene, o.normal),
                    (n.rays, n.steps, n.scene, n.normal),
                    "{what} {name}"
                );
                if pass == PASS_MARCH || pass == PASS_EDGES {
                    eprintln!("{what} {name}: было {o:?}");
                    eprintln!("{what} {name}: стало {n:?}");
                    // Порог 92 %: с R5г нормаль не считает плоскости, и полная нормаль
                    // сама стала дешевле (выигрыш у лучей краёв 10 → 9 %).
                    assert!(
                        n.objects * 100 <= o.objects * 92,
                        "{what} {name}: {o:?} → {n:?}"
                    );
                    assert!(n.forms < o.forms, "{what} {name}: {o:?} → {n:?}");
                } else {
                    assert_eq!(o, n, "{what} {name}: нормали там нет");
                }
            }
        }
    }
}

/// Длинный шаг в пустоте (7.18д4): шагов у грубого прохода и теней меньше, лучей
/// столько же; картинка почти та же — сдвигаются точки мягких полутеней и затенения
/// углов (у поля углы чуть светлее: раньше дальняя проба упиралась в размер клетки).
#[test]
#[ignore = "нужен драйвер Vulkan"]
fn level_view_free_step() {
    use reyvec_gpu::for_lab::{PASS_CONE, PASS_MARCH, PASS_SHADOWS, RAY_PASS_NAMES};
    let options = GpuOptions {
        validation: true,
        gpu: None,
    };
    let scene = HeadlessScene {
        width: 640,
        height: 360,
        time: 1.0,
        shader_error: false,
        scene: DemoScene::File,
        msaa: Msaa::X4,
        perceptual_edges: false,
        fill: reyvec_gpu::FillMode::Triangles,
        zoom: false,
        files: reyvec_gpu::UserFiles::default(),
    };
    for render in [reyvec_gpu::LevelRender::Sdf, reyvec_gpu::LevelRender::Field] {
        let play = HeadlessPlay {
            start: Some([-0.6, -0.5]),
            ..Default::default()
        };
        LEVEL_VIEW.set(true);
        LEVEL_RENDER.set(render);
        let mut frames = Vec::new();
        for (off, counted) in [(true, false), (false, false), (true, true), (false, true)] {
            FREE_OFF.set(off);
            SPACE_COUNTERS.set(counted);
            frames.push(render_headless_play(&options, &scene, Some(&play)));
        }
        FREE_OFF.set(false);
        SPACE_COUNTERS.set(false);
        LEVEL_RENDER.set(reyvec_gpu::LevelRender::Sdf);
        LEVEL_VIEW.set(false);
        let frames: Vec<HeadlessImage> = frames.into_iter().map(|f| f.expect("кадр")).collect();
        assert_eq!(validation_error_count(), 0, "ошибки валидации Vulkan");
        let what = format!("{render:?}");
        for (k, how) in [(0, "шаг по клетке"), (1, "длинный шаг")] {
            if let Some(t) = &frames[k].gpu_timings {
                eprintln!("{what}, {how}: {}", t.describe());
            }
        }
        let (changed, worst, mean) = image_diff(&frames[0].image, &frames[1].image);
        let pixels = frames[0].image.rgba.len() / 4;
        let far = frames[0]
            .image
            .rgba
            .chunks(4)
            .zip(frames[1].image.rgba.chunks(4))
            .filter(|(a, b)| a.iter().zip(*b).any(|(x, y)| x.abs_diff(*y) > 8))
            .count();
        eprintln!(
            "{what}: больше 2 ступеней {changed}, больше 8 — {far} из {pixels}, \
             наибольшая {worst}, среднее {mean:.3}"
        );
        assert!(
            far * 2000 <= pixels,
            "{what}: {far} точек сильно отличаются"
        );
        let old = frames[2].space_stats.and_then(|s| s.rays).expect("лучи");
        let new = frames[3].space_stats.and_then(|s| s.rays).expect("лучи");
        for (pass, name) in RAY_PASS_NAMES.iter().enumerate() {
            let (o, n) = (old[pass], new[pass]);
            let per = |c: reyvec_gpu::RayCounts| c.steps as f64 / c.rays.max(1) as f64;
            eprintln!("{what} {name}: шагов на луч {:.2} → {:.2}", per(o), per(n));
            if pass == PASS_MARCH {
                assert_eq!(o.rays, n.rays, "{what} {name}: луч на пиксель");
            }
        }
        let per = |c: reyvec_gpu::RayCounts| c.steps as f64 / c.rays.max(1) as f64;
        let (oc, nc) = (old[PASS_CONE], new[PASS_CONE]);
        assert!(per(nc) < per(oc) * 0.97, "{what}: грубо {oc:?} → {nc:?}");
        let (os, ns) = (old[PASS_SHADOWS], new[PASS_SHADOWS]);
        assert!(per(ns) <= per(os), "{what}: тени {os:?} → {ns:?}");
        if render == reyvec_gpu::LevelRender::Field {
            assert!(per(ns) < per(os) * 0.92, "{what}: тени {os:?} → {ns:?}");
        }
    }
}

/// «Углы из поля» (7.10г) меняют картинку чуть-чуть: только у тонких краёв.
#[test]
#[ignore = "нужен драйвер Vulkan"]
fn ao_from_field_stays_close() {
    let options = GpuOptions {
        validation: true,
        gpu: None,
    };
    let exact = render_headless(&options, &hollow_side()).expect("кадр");
    AO_FROM_FIELD.set(true);
    let field = render_headless(&options, &hollow_side());
    AO_FROM_FIELD.set(false);
    let field = field.expect("кадр с углами из поля");
    let (changed, worst, mean) = image_diff(&exact.image, &field.image);
    eprintln!("углы из поля: {changed} пикселей, наибольшая {worst}, средняя {mean:.3}");
    let total = exact.image.rgba.len() / 4;
    assert!(
        changed * 20 < total,
        "отличаются {changed} пикселей из {total}"
    );
    assert!(mean < 1.0, "средняя разница {mean}");
}

/// Тени по полю (7.10в) рисуют то же, что точные: поле лишь пропускает точки луча, где
/// полутени заведомо нет. Полая коробка сбоку — самый трудный вид: луч к солнцу идёт
/// вдоль стенок, и там, где он перестаёт шагать по полю, сдвиг полос полутени виден
/// первым.
#[test]
#[ignore = "нужен драйвер Vulkan"]
fn field_shadows_match_exact_ones() {
    let options = GpuOptions {
        validation: true,
        gpu: None,
    };
    let with = render_headless(&options, &hollow_side()).expect("кадр с полем");
    assert!(with.field.is_some(), "поле считалось");
    FIELD_OFF.set(true);
    let without = render_headless(&options, &hollow_side());
    FIELD_OFF.set(false);
    let without = without.expect("кадр без поля");
    assert!(without.field.is_none(), "поле выключено");
    let (changed, worst, _) = image_diff(&with.image, &without.image);
    eprintln!("поле: {changed} пикселей, наибольшая {worst}");
    // Полосы полутени сдвигаются чуть-чуть (до 21 из 255 у стыка стенок на lavapipe),
    // пятен с резкими краями нет. Пропуск свободных проб углов картинку не меняет.
    let total = with.image.rgba.len() / 4;
    assert!(
        changed * 200 < total,
        "отличаются {changed} пикселей из {total}"
    );
    assert!(worst < 48, "наибольшая разница канала {worst}");
}
