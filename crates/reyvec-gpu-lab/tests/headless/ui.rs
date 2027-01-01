//! Интерфейс игры и кадр 2D без окна.

use super::*;

/// Нужен драйвер Vulkan. В CI запускается на программном lavapipe:
/// `cargo test -p reyvec-gpu -- --include-ignored`.
/// Интерфейс игры (И.1): скруглённый блок с обводкой и буквы поверх кадра.
/// Окно 480×270 — четверть экрана 1920×1080, все размеры файла делятся на 4.
#[test]
#[ignore = "нужен драйвер Vulkan"]
fn game_ui_draws_blocks_and_text() {
    const SRC: &str = r#"
        screen Test {
            Rect().size(400, 200).background(#FF0000).radius(80)
                .border(#0000FF, 16).anchor(top_left, margin: 40)
            Text("Ш").text_size(240).color(#FFFFFF).anchor(bottom_right, margin: 40)
        }
    "#;
    let options = GpuOptions {
        validation: true,
        gpu: None,
    };
    let errors = validation_error_count();
    let plain = render_triangle_headless(&options, 480, 270).expect("кадр без интерфейса");
    GAME_UI.set(Some(SRC));
    let img = render_triangle_headless(&options, 480, 270);
    GAME_UI.set(None);
    let img = img.expect("кадр с интерфейсом");
    assert_eq!(validation_error_count(), errors, "ошибки проверки Vulkan");

    // Блок: окно 10..110 × 10..60, скругление 20, обводка 4 пикселя.
    let center = img.pixel(60, 35);
    assert!(
        center[0] > 250 && center[1] < 5 && center[2] < 5,
        "середина блока {center:?}"
    );
    let border = img.pixel(60, 11);
    assert!(
        border[2] > 250 && border[0] < 5,
        "обводка сверху {border:?}"
    );
    // Угол прямоугольника срезан скруглением: там кадр, как без интерфейса.
    assert_eq!(img.pixel(11, 11), plain.pixel(11, 11), "угол блока");
    // Рядом с блоком интерфейса нет.
    assert_eq!(img.pixel(130, 35), plain.pixel(130, 35), "справа от блока");

    // Буква в правом нижнем углу: много светлых точек, которых не было без
    // интерфейса, и есть промежуточные (край сглажен).
    let (mut white, mut soft) = (0, 0);
    for y in 150..260 {
        for x in 360..470 {
            let (a, b) = (img.pixel(x, y), plain.pixel(x, y));
            if a == b {
                continue;
            }
            if a[0] > 245 && a[1] > 245 && a[2] > 245 {
                white += 1;
            } else {
                soft += 1;
            }
        }
    }
    assert!(white > 300, "светлых точек буквы {white}");
    assert!(soft > 20, "точек на краю буквы {soft}");
    // Второй слой — своей командой: блок 430..470 × 10..40.
    let top = img.pixel(450, 25);
    assert!(
        top[1] > 250 && top[0] < 5 && top[2] < 5,
        "блок второго слоя {top:?}"
    );
}

/// Прокрутка (И.8б): высокий блок внутри `Scroll` виден только в её окне, буквы и
/// блок обрезаны ровно по краю.
/// Окно 480×270 — четверть экрана 1920×1080.
#[test]
#[ignore = "нужен драйвер Vulkan"]
fn game_ui_scroll_clips_its_content() {
    const SRC: &str = r#"
        screen Test {
            Scroll {
                Rect().size(400, 800).background(#FF0000).radius(40)
            }
            .size(400, 200).anchor(top_left, margin: 40)
        }
    "#;
    let options = GpuOptions {
        validation: true,
        gpu: None,
    };
    let errors = validation_error_count();
    let plain = render_triangle_headless(&options, 480, 270).expect("кадр без интерфейса");
    GAME_UI.set(Some(SRC));
    let img = render_triangle_headless(&options, 480, 270);
    GAME_UI.set(None);
    let img = img.expect("кадр с интерфейсом");
    assert_eq!(validation_error_count(), errors, "ошибки проверки Vulkan");
    // Окно прокрутки 10..110 × 10..60: внутри красно, у нижнего края тоже (блок
    // идёт дальше, а не скругляется), ниже — кадр как без интерфейса.
    for (x, y) in [(60, 35), (60, 58), (12, 58)] {
        let p = img.pixel(x, y);
        assert!(p[0] > 250 && p[1] < 5 && p[2] < 5, "({x}, {y}) {p:?}");
    }
    for (x, y) in [(60, 62), (60, 120), (60, 200)] {
        assert_eq!(
            img.pixel(x, y),
            plain.pixel(x, y),
            "под прокруткой ({x}, {y})"
        );
    }
}

/// Поворот (И.11ж): длинная красная полоса с `.rotate(90)` стоит торчком посередине
/// окна, а там, где она лежала бы без поворота, — кадр как без интерфейса.
/// Окно 480×270 — четверть экрана 1920×1080.
#[test]
#[ignore = "нужен драйвер Vulkan"]
fn game_ui_rotates_blocks() {
    const SRC: &str = r#"
        screen Test {
            Rect().size(800, 40).background(#FF0000).anchor(center).rotate(90)
        }
    "#;
    let options = GpuOptions {
        validation: true,
        gpu: None,
    };
    let errors = validation_error_count();
    let plain = render_triangle_headless(&options, 480, 270).expect("кадр без интерфейса");
    GAME_UI.set(Some(SRC));
    let img = render_triangle_headless(&options, 480, 270);
    GAME_UI.set(None);
    let img = img.expect("кадр с интерфейсом");
    assert_eq!(validation_error_count(), errors, "ошибки проверки Vulkan");
    // Полоса 10×200 пикселей окна: x 235..245, y 35..235.
    for (x, y) in [(240, 45), (240, 135), (240, 225)] {
        let p = img.pixel(x, y);
        assert!(p[0] > 250 && p[1] < 5 && p[2] < 5, "({x}, {y}) {p:?}");
    }
    for (x, y) in [(160, 135), (320, 135)] {
        assert_eq!(img.pixel(x, y), plain.pixel(x, y), "({x}, {y})");
    }
}

/// Оформление интерфейса (И.6а): градиент слева направо и цветная тень под блоком;
/// картинка (И.6б).
/// Окно 480×270 — четверть экрана 1920×1080.
#[test]
#[ignore = "нужен драйвер Vulkan"]
fn game_ui_draws_gradient_and_shadow() {
    const SRC: &str = r#"
        screen Test {
            Rect().size(400, 120).background(gradient(#FF0000, #0000FF, 90))
                .shadow(#00FF00, 16, y: 40).anchor(top_left, margin: 40)
            Rect().size(200, 120).background(image("test.png"))
                .anchor(bottom_left, margin: 40)
        }
    "#;
    let options = GpuOptions {
        validation: true,
        gpu: None,
    };
    let errors = validation_error_count();
    let plain = render_triangle_headless(&options, 480, 270).expect("кадр без интерфейса");
    GAME_UI.set(Some(SRC));
    let img = render_triangle_headless(&options, 480, 270);
    GAME_UI.set(None);
    let img = img.expect("кадр с интерфейсом");
    assert_eq!(validation_error_count(), errors, "ошибки проверки Vulkan");

    // Блок: окно 10..110 × 10..40. Слева красный, справа синий, в середине поровну.
    let (left, mid, right) = (img.pixel(12, 25), img.pixel(60, 25), img.pixel(108, 25));
    assert!(left[0] > 240 && left[2] < 60, "левый край {left:?}");
    assert!(right[2] > 240 && right[0] < 60, "правый край {right:?}");
    assert!(
        mid[0] > 100 && mid[2] > 100 && mid[0].abs_diff(mid[2]) < 30,
        "середина {mid:?}"
    );
    // Тень: прямоугольник 10..110 × 20..50 с краем, размытым на 4 пикселя. Ниже блока
    // она зеленит кадр, сильнее у блока; дальше края размытия кадра не трогает.
    let near = img.pixel(60, 43);
    let soft = img.pixel(60, 51);
    let (pn, ps) = (plain.pixel(60, 43), plain.pixel(60, 51));
    assert!(
        near[1] > pn[1].saturating_add(80),
        "тень у блока {near:?}, было {pn:?}"
    );
    assert!(
        soft[1] > ps[1] && soft[1] < near[1],
        "мягкий край тени {soft:?}, было {ps:?}"
    );
    assert_eq!(img.pixel(60, 58), plain.pixel(60, 58), "за тенью");
    // Картинка (И.6б): окно 10..60 × 230..260, слева красная, справа синяя.
    let (l, r) = (img.pixel(14, 245), img.pixel(56, 245));
    assert!(l[0] > 230 && l[2] < 90, "левая половина картинки {l:?}");
    assert!(r[2] > 230 && r[0] < 90, "правая половина картинки {r:?}");
    assert_eq!(
        img.pixel(70, 245),
        plain.pixel(70, 245),
        "справа от картинки"
    );
}

/// Живые фоны (И.6г): программа из файла игры собирается на лету и рисует блок;
/// фон меню песочницы собирается и греет низ; сломанная программа не роняет кадр.
/// Окно 480×270 — четверть экрана 1920×1080.
#[test]
#[ignore = "нужен драйвер Vulkan"]
fn game_ui_draws_live_backgrounds() {
    const SRC: &str = r#"
        screen Test {
            Rect().size(200, 120).background(shader("test_fx.slang"))
                .anchor(top_left, margin: 40)
            Rect().size(400, 200).background(shader("fx/sparks.slang"))
                .anchor(bottom_right, margin: 40)
            Rect().size(200, 120).background(shader("bad.slang"))
                .anchor(bottom_left, margin: 40)
            Rect().size(100, 60).background(video("test.webm"))
                .anchor(top, margin: 40)
        }
    "#;
    let options = GpuOptions {
        validation: true,
        gpu: None,
    };
    let errors = validation_error_count();
    let plain = render_triangle_headless(&options, 480, 270).expect("кадр без интерфейса");
    GAME_UI.set(Some(SRC));
    let img = render_triangle_headless(&options, 480, 270);
    GAME_UI.set(None);
    let img = img.expect("кадр с интерфейсом");
    assert_eq!(validation_error_count(), errors, "ошибки проверки Vulkan");

    // Простой фон: окно 10..60 × 10..40, слева красный, справа синий.
    let (l, r) = (img.pixel(12, 25), img.pixel(58, 25));
    assert!(l[0] > 230 && l[2] < 100, "левый край фона {l:?}");
    assert!(r[2] > 230 && r[0] < 100, "правый край фона {r:?}");
    // Фон меню: окно 370..470 × 210..260, внизу жар — красного больше синего.
    let warm = img.pixel(420, 258);
    assert_ne!(warm, plain.pixel(420, 258), "фон меню нарисован");
    assert!(warm[0] > warm[2] + 20, "жар внизу {warm:?}");
    // Сломанная программа: блок пустой, кадр как без интерфейса.
    assert_eq!(img.pixel(35, 245), plain.pixel(35, 245), "сломанный фон");
    // Ролик (Вд.2б): кадр залит в текстуру потока командами кадра — окно 227..253 × 10..25.
    let v = img.pixel(240, 17);
    assert!(v[0] > 230 && v[1] < 30 && v[2] > 230, "кадр ролика {v:?}");
}

/// Экран интерфейса в мире (И.7): экран .rui рисуется в свою картинку, и сцена «3D»
/// кладёт её на `Screen`: верх красный, низ синий — картинка не перевёрнута. Без
/// экрана интерфейса там тёмная заглушка.
#[test]
#[ignore = "нужен драйвер Vulkan"]
fn world_screen_shows_its_ui() {
    const SCENE: &str = r#"(
format: "reyvec-space",
version: 1,
camera: Some((eye: (0.0, 1.0, 3.0), look_at: (0.0, 1.0, 0.0))),
materials: [(name: "пол", color: (0.18, 0.19, 0.21), grid: true)],
lamps: [(at: (1.5, 2.5, 2.0), color: (1.0, 1.0, 1.0), power: 6.0, range: 8.0)],
objects: [(name: "пол", material: "пол", shape: Plane(normal: (0.0, 1.0, 0.0), offset: 0.0))],
meshes: [(name: "табло", mesh: Screen(ui: "board", size: (2.0, 1.0), pixels: (256, 128)),
    at: (0.0, 1.0, 0.0))],
)"#;
    const UI: &str = r#"screen Board {
        Column {
            Rect().size(100%, 50%).background(#FF0000)
            Rect().size(100%, 50%).background(#0000FF)
        }.size(100%, 100%)
    }"#;
    let options = GpuOptions {
        validation: true,
        gpu: None,
    };
    let errors = validation_error_count();
    let scene = HeadlessScene {
        width: 320,
        height: 240,
        time: 0.0,
        shader_error: false,
        scene: DemoScene::Space,
        msaa: Msaa::Off,
        perceptual_edges: false,
        fill: reyvec_gpu::FillMode::default(),
        zoom: false,
        files: reyvec_gpu::UserFiles {
            space: Some(SCENE.into()),
            ..Default::default()
        },
    };
    let dark = render_headless(&options, &scene).expect("кадр с заглушкой");
    WORLD_UI.set(Some(("board", UI, [256, 128])));
    let lit = render_headless(&options, &scene);
    WORLD_UI.set(None);
    let lit = lit.expect("кадр с экраном");
    assert_eq!(validation_error_count(), errors, "ошибки проверки Vulkan");
    // Табло 2×1 м в 3 м от камеры — середина кадра. Верх и низ табло.
    let (top, bottom) = (lit.pixel(160, 100), lit.pixel(160, 140));
    let (dt, db) = (dark.pixel(160, 100), dark.pixel(160, 140));
    assert!(top[0] > top[2] + 80, "верх красный {top:?}");
    assert!(bottom[2] > bottom[0] + 80, "низ синий {bottom:?}");
    assert!(
        top[0] > dt[0].saturating_add(80) && bottom[2] > db[2].saturating_add(80),
        "с экраном ярче заглушки: {top:?} {bottom:?}, было {dt:?} {db:?}"
    );
}

#[test]
#[ignore = "нужен драйвер Vulkan"]
fn triangle_is_drawn() {
    let options = GpuOptions {
        validation: true,
        gpu: None,
    };
    let img = render_triangle_headless(&options, 128, 64).expect("рисование без окна");
    eprintln!("Нарисовано на: {}", img.adapter);

    // Угол: фон. Картинка в sRGB, как окно: видеокарта перевела линейный цвет в sRGB.
    let corner = img.pixel(0, 0);
    let srgb = |c: f32| {
        if c <= 0.003_130_8 {
            c * 12.92
        } else {
            1.055 * c.powf(1.0 / 2.4) - 0.055
        }
    };
    let [r, g, b, a] = reyvec_gpu::CLEAR_COLOR;
    let expect_bg = [srgb(r), srgb(g), srgb(b), a].map(|c| (c * 255.0).round() as u8);
    for ch in 0..4 {
        assert!(
            corner[ch].abs_diff(expect_bg[ch]) <= 1,
            "угол {corner:?}, ожидали фон {expect_bg:?}"
        );
    }

    // Центр: внутри треугольника, смесь трёх цветов, заметно ярче фона.
    let center = img.pixel(64, 32);
    assert!(
        center[0] > 60 && center[1] > 60 && center[2] > 60,
        "центр {center:?}"
    );

    // Верхняя вершина красная: точка чуть ниже неё заметно краснее остальных каналов.
    // Y вверх: вершина (0, 0.6) в NDC оказывается в верхней части картинки.
    let near_top = img.pixel(64, 17);
    assert!(
        near_top[0] > near_top[1] && near_top[0] > near_top[2],
        "у верхней вершины {near_top:?}"
    );

    // Слева: шахматка из текстуры (центр приходится на светлую клетку).
    // Её цвет хранится в sRGB, видеокарта переводит его в линейный при чтении.
    let checker = img.pixel(27, 32);
    assert!(
        checker[0] > 180 && checker[1] > 170 && checker[2] > 200,
        "шахматка {checker:?}"
    );
    // Справа: круг с оранжевым оттенком.
    let disk = img.pixel(101, 32);
    assert!(
        disk[0] > 220 && disk[1] > 180 && disk[2] < 160,
        "круг {disk:?}"
    );

    // Замеры проходов: на lavapipe метки времени есть, проходы графа по порядку.
    let t = img.gpu_timings.as_ref().expect("замеры видеокарты");
    eprintln!("Видеокарта на кадр: {}", t.describe());
    let names: Vec<_> = t.passes.iter().map(|p| p.name).collect();
    assert_eq!(names.last(), Some(&"чтение"), "проходы {names:?}");
    assert!(t.passes.iter().all(|p| p.ms >= 0.0));
    let sum: f64 = t.passes.iter().map(|p| p.ms).sum();
    assert!(
        (sum - t.total_ms).abs() < 1e-6,
        "сумма {sum} и всего {}",
        t.total_ms
    );

    assert_eq!(validation_error_count(), 0, "ошибки валидации Vulkan");
}
