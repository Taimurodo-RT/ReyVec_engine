//! Кадры графики без окна (Ар.5а): проверки, которые рисуют настоящие сцены из файлов
//! (`.rspace`, `.rscene`, `.rui`) на видеокарте и сравнивают картинки. Живут вне
//! `reyvec-gpu`, чтобы графика не знала форматов файлов: она получает только то, что
//! рисовать. Нужен драйвер Vulkan (в CI — программный lavapipe), поэтому тесты помечены
//! `#[ignore]` и запускаются с `--ignored`.

mod test_game;

use reyvec_gpu::*;

use reyvec_gpu::validation_error_count;

use reyvec_vector::SceneItem;

/// Правки уровня 3D в редакторе (перенос предмета, смена сцены).
mod level_edit;

mod level;
/// Тени моделей из файлов картами (Тр.1) и через RT-ядра (Тр.1б).
mod model_shadows;
mod space;
mod space_light;
mod ui;

/// Кадр без окна с игрой из `reyvec-scene` (как у хозяина).
fn render_headless(options: &GpuOptions, scene: &HeadlessScene) -> Result<HeadlessImage, GpuError> {
    render_headless_play(options, scene, None)
}

fn render_headless_play(
    options: &GpuOptions,
    scene: &HeadlessScene,
    play: Option<&HeadlessPlay>,
) -> Result<HeadlessImage, GpuError> {
    let mut game = crate::test_game::TestGame::default();
    // Интерфейс игры поверх кадра (И.1) и экран в мире (И.7): экраны разбирает проверка,
    // графика получает готовые рисунки.
    let mut screens = GAME_UI.get().map(game_ui_screens);
    let size = [scene.width as f32, scene.height as f32];
    let layers: Vec<_> = screens
        .iter_mut()
        .flat_map(|(screen, top)| {
            let (draw, atlas) = screen.draw_with_atlas(size);
            let (top_draw, top_atlas) = top.draw_with_atlas(size);
            [(draw, atlas, 1), (top_draw, top_atlas, 2)]
        })
        .collect();
    let mut world_screen = WORLD_UI.get().map(|(name, src, pixels)| {
        (
            name,
            reyvec_ui::UiScreen::parse(src).expect("экран в мире разбирается"),
            pixels,
        )
    });
    let world: Vec<WorldUi<'_>> = world_screen
        .iter_mut()
        .map(|(name, screen, pixels)| {
            let (draw, atlas) = screen.draw_with_atlas([pixels[0] as f32, pixels[1] as f32]);
            WorldUi {
                name,
                draw: draw.paint(),
                atlas,
                key: 1,
                pixels: *pixels,
            }
        })
        .collect();
    let before = SPACE_BEFORE
        .get()
        .map(|text| reyvec_space::SpaceScene::parse_in(text, None).expect("прежний файл 3D"));
    let layers: Vec<_> = layers.iter().map(|(d, a, k)| (d.paint(), *a, *k)).collect();
    let knobs = LabKnobs {
        game_ui: &layers,
        world_ui: &world,
        space_before: before.as_ref(),
        field_off: FIELD_OFF.get(),
        ao_from_field: AO_FROM_FIELD.get(),
        space_scale: SPACE_SCALE.get(),
        level_view: LEVEL_VIEW.get(),
        no_mesh_msaa: NO_MESH_MSAA.get(),
        no_direct: NO_DIRECT.get(),
        no_shadow_maps: NO_SHADOW_MAPS.get(),
        exact_near_ao: EXACT_NEAR_AO.get(),
        level_render: LEVEL_RENDER.get(),
        level_edit: LEVEL_EDIT.get(),
        level_warm: LEVEL_WARM.get(),
        free_off: FREE_OFF.get(),
        sphere_grid: SPHERE_GRID.get(),
        spheres_only: SPHERES_ONLY.get(),
        full_normal: FULL_NORMAL.get(),
        level_field_in_loop: LEVEL_FIELD_IN_LOOP.get(),
        space_counters: SPACE_COUNTERS.get(),
        edge_probe: EDGE_PROBE.get(),
        edge_creases: EDGE_CREASES.get(),
        edge_shadow_reuse: EDGE_SHADOW_REUSE.get(),
        edge_far: EDGE_FAR.get(),
        post_aa: POST_AA.get(),
        triangles: TRIANGLES.get(),
        plane_shadows: PLANE_SHADOWS.get(),
        model_shadow_maps: MODEL_SHADOW_MAPS.get(),
        model_rt_shadows: MODEL_RT_SHADOWS.get(),
        terrain_triangles: TERRAIN_TRIANGLES.get(),
        models_per_frame: MODELS_PER_FRAME.get(),
        model_clusters: MODEL_CLUSTERS.get(),
        model_occlusion: MODEL_OCCLUSION.get(),
        space_fsr1: SPACE_FSR1.get(),
        space_rcas: SPACE_RCAS.get(),
        space_rt: SPACE_RT.get(),
        sun_cache: SUN_CACHE.get(),
        shadow_reuse: SHADOW_REUSE.get(),
        glow: GLOW.get(),
        reflections: REFLECTIONS.get(),
        path_frames: PATH_FRAMES.get(),
        frames: FRAMES.get(),
        path_bounces: PATH_BOUNCES.get(),
        glossy: GLOSSY.get(),
        poison_only: POISON_ONLY.get(),
        warm_scene: WARM_SCENE.get(),
        poison: POISON.get(),
    };
    let image = reyvec_gpu::render_headless_lab(options, scene, play, &mut game, &knobs)?;
    MESH_COUNTS.set(image.mesh_samples);
    UPLOADS.set(image.uploads);
    Ok(image)
}

/// Экран интерфейса для проверок (И.1) со своими живыми фонами, картинкой и кадром
/// ролика, и второй слой поверх (И.4а).
fn game_ui_screens(src: &str) -> (reyvec_ui::UiScreen, reyvec_ui::UiScreen) {
    let mut screen = reyvec_ui::UiScreen::parse(src).expect("экран разбирается");
    // Живые фоны для проверок (И.6г): простой (слева красный, справа синий),
    // настоящий фон меню песочницы и сломанный.
    screen.set_effect(
        "test_fx.slang",
        "float4 effect(float2 uv, float2 size, float time) { return float4(1.0 - uv.x, 0.0, uv.x, 1.0); }",
    );
    screen.set_effect(
        "fx/sparks.slang",
        include_str!("../../../../ui/fx/sparks.slang"),
    );
    screen.set_effect("bad.slang", "float4 effect(");
    // Картинка для проверок (И.6б): слева красная, справа синяя.
    screen.set_image(
        "test.png",
        reyvec_ui::image::UiImage::new(
            4,
            1,
            [
                [255, 0, 0, 255],
                [255, 0, 0, 255],
                [0, 0, 255, 255],
                [0, 0, 255, 255],
            ]
            .concat(),
        ),
    );
    // Кадр ролика для проверок (Вд.2б): весь пурпурный, идёт потоком.
    screen.set_video_frame(
        "test.webm",
        reyvec_ui::image::UiImage::new(2, 2, [255, 0, 255, 255].repeat(4)),
    );
    let top = reyvec_ui::UiScreen::parse(
        "screen Top { Rect().size(160, 120).background(#00FF00).anchor(top_right, margin: 40) }",
    )
    .expect("второй слой разбирается");
    (screen, top)
}

/// Тесты, которые меняют общий переключатель упаковки форм
/// ([`reyvec_sdf::shape3d::PART_BOUNDS`]), держат этот замок: иначе переключатель
/// меняется между двумя кадрами, и кадры расходятся.
fn shape_flags_lock() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

/// Рисует кадр сцены этапа 2 (треугольник и спрайты в момент `time = 0`) в картинку `width × height`.
fn render_triangle_headless(
    options: &GpuOptions,
    width: u32,
    height: u32,
) -> Result<HeadlessImage, GpuError> {
    render_headless(
        options,
        &HeadlessScene {
            width,
            height,
            time: 0.0,
            shader_error: false,
            scene: DemoScene::Gpu,
            msaa: Msaa::Off,
            perceptual_edges: false,
            fill: reyvec_gpu::FillMode::PerShape,
            zoom: false,
            files: reyvec_gpu::UserFiles::default(),
        },
    )
}

thread_local! {
    /// Кадр без запечённого поля (для сравнения с кадром с полем).
    /// Экран интерфейса игры (.rui) поверх кадра (И.1).
    static GAME_UI: std::cell::Cell<Option<&'static str>> =
        const { std::cell::Cell::new(None) };
    /// Экран интерфейса в мире (И.7): имя (`ui` у `Screen` сцены), текст .rui и размер
    /// картинки.
    static WORLD_UI: std::cell::Cell<Option<(&'static str, &'static str, [u32; 2])>> =
        const { std::cell::Cell::new(None) };
    static FIELD_OFF: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Кадр с «углами из поля» (7.10г).
    static AO_FROM_FIELD: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Разрешение сцены «3D» (7.14).
    static SPACE_SCALE: std::cell::Cell<reyvec_gpu::SpaceScale> =
        const { std::cell::Cell::new(reyvec_gpu::SpaceScale::Full) };
    /// 2.5D-вид уровня из файла (7.9).
    static LEVEL_VIEW: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Полигоны без образцов MSAA (7.18е2).
    static NO_MESH_MSAA: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Кадр «3D» через картинку сцены, как до 7.20а.
    static NO_DIRECT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Образцы полигонов, которые умеет видеокарта прошлого кадра (7.18е2).
    static MESH_COUNTS: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
    /// Треугольники без карт теней ламп (7.18е).
    static NO_SHADOW_MAPS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Треугольники с ближней пробой затенения в углах по формам (8.20г).
    static EXACT_NEAR_AO: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Как рисуется 2.5D-вид (7.9б).
    static LEVEL_RENDER: std::cell::Cell<reyvec_gpu::LevelRender> =
        const { std::cell::Cell::new(reyvec_gpu::LevelRender::Sdf) };
    /// Правка снимка мира в 2.5D-виде (7.18г)…
    static LEVEL_EDIT: std::cell::Cell<Option<fn(&mut reyvec_frame::Scene)>> =
        const { std::cell::Cell::new(None) };
    /// …и кадр до неё, чтобы поле испеклось без правки и перепеклось кусками.
    static LEVEL_WARM: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Шаг в пустоте не длиннее клетки сетки, как до 7.18д4.
    static FREE_OFF: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Сетка отсева по шарам-границам, как до 8.8а.
    static SPHERE_GRID: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static SPHERES_ONLY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Нормаль по всей сцене, как до 7.18д5.
    static FULL_NORMAL: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Поле уровня в общем переборе объектов, как до 7.18д3.
    static LEVEL_FIELD_IN_LOOP: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Кадр со счётчиками лучей (7.18д2).
    static SPACE_COUNTERS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Замер краёв по частям (8.1).
    static EDGE_PROBE: std::cell::Cell<reyvec_gpu::EdgeProbe> =
        const { std::cell::Cell::new(reyvec_gpu::EdgeProbe::Off) };
    /// Складки без доп. лучей (8.2); как в песочнице, по умолчанию включены.
    static EDGE_CREASES: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
    /// Точные тени краёв только у границы тени (8.2б); по умолчанию включены.
    static EDGE_SHADOW_REUSE: std::cell::Cell<bool> =
        const { std::cell::Cell::new(true) };
    /// Края: два луча вдали (8.11б), порог в метрах; как в песочнице, по умолчанию 0 —
    /// выключено.
    static EDGE_FAR: std::cell::Cell<f32> = const { std::cell::Cell::new(0.0) };
    /// Сглаживание 3D по картинке вместо лучей краёв (8.12а); по умолчанию выключено.
    static POST_AA: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Режим «треугольники» для 3D (8.20б).
    static TRIANGLES: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Тени моделей от плоскостей граней, как до 8.15 (обычно — от кирпичей поля).
    static PLANE_SHADOWS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static MODEL_SHADOW_MAPS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Тени моделей по треугольникам через RT-ядра (Тр.1б).
    static MODEL_RT_SHADOWS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Земля треугольниками (Тр.3б).
    static TERRAIN_TRIANGLES: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static MODELS_PER_FRAME: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Кусочки моделей (Кл.1); по умолчанию, как в песочнице, включены.
    static MODEL_CLUSTERS: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
    /// Отсев закрытых кусочков моделей (Кл.2); по умолчанию, как в песочнице, включён.
    static MODEL_OCCLUSION: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
    /// Растяжение FSR 1 уменьшенной «3D»; по умолчанию, как в песочнице, выключено.
    static SPACE_FSR1: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Резкость RCAS при FSR 1; по умолчанию, как в песочнице, включена.
    static SPACE_RCAS: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
    /// Тени через RT-ядра (опыт Р1); по умолчанию, как в песочнице, выключены.
    static SPACE_RT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Кэш солнца (опыт Р2); по умолчанию выключен. В тестах карта меньше и печётся
    /// целиком в первом же кадре.
    static SUN_CACHE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Тени из прошлого кадра (опыт Р3): снимаемому кадру предшествует кадр с той же
    /// камерой на 1/20 секунды раньше.
    static SHADOW_REUSE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Свечение и переход к белому в сцене «3D» (8.16); в тестах по умолчанию выключено.
    static GLOW: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Отражения у блестящих материалов (Л1).
    static REFLECTIONS: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
    /// Эталон 3D: сколько кадров копить (снимается последний); 0 — эталон выключен.
    static PATH_FRAMES: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
    /// Сколько кадров рисовать подряд и снять последний (0 и 1 — один; Кл.2: второму
    /// кадру есть пирамида глубины прошлого).
    static FRAMES: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
    /// Отскоки путей эталона.
    static PATH_BOUNCES: std::cell::Cell<u32> =
        const { std::cell::Cell::new(reyvec_gpu::for_lab::PATH_BOUNCES) };
    /// Размытые отражения шероховатых материалов (Л2).
    static GLOSSY: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
    /// Мусором залиты только картинки с этим именем (8.0).
    static POISON_ONLY: std::cell::Cell<Option<&'static str>> =
        const { std::cell::Cell::new(None) };
    /// Файл сцены «3D» в кадрах перед снимаемым (редактор правит уровень между кадрами).
    static SPACE_BEFORE: std::cell::Cell<Option<&'static str>> =
        const { std::cell::Cell::new(None) };
    /// Сцена кадра перед снимаемым (редактор переключил сцену между кадрами).
    static WARM_SCENE: std::cell::Cell<Option<DemoScene>> =
        const { std::cell::Cell::new(None) };
    /// Были ли в снимаемом кадре копирования новых фигур.
    static UPLOADS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Временные картинки залиты мусором (8.0).
    static POISON: std::cell::Cell<Option<reyvec_gpu::for_lab::Poison>> =
        const { std::cell::Cell::new(None) };
}

/// Кадр сцены `file` с кусочками и без (в режимах «как обычно» и, при `tries` 2,
/// «треугольники»). `hidden` — кадр должен отбросить закрытые другими куски.
fn clusters_keep_the_frame(file: &str, tries: usize, hidden: bool) {
    let options = GpuOptions {
        validation: true,
        gpu: None,
    };
    let errors = validation_error_count();
    let scene = HeadlessScene {
        width: 320,
        height: 240,
        time: 0.7,
        shader_error: false,
        scene: DemoScene::Space,
        msaa: Msaa::X4,
        perceptual_edges: false,
        fill: reyvec_gpu::FillMode::default(),
        zoom: false,
        files: reyvec_gpu::UserFiles {
            space: Some(file.into()),
            space_dir: Some(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenes/3d").into()),
            ..Default::default()
        },
    };
    for (triangles, occlusion) in [(false, false), (false, true), (true, true)]
        .into_iter()
        .filter(|&(t, _)| !t || tries > 1)
    {
        TRIANGLES.set(triangles);
        MODEL_OCCLUSION.set(occlusion);
        // Два кадра: первому пирамиды прошлого кадра нет, второй отсеивает по ней.
        FRAMES.set(2);
        let with = render_headless(&options, &scene).expect("кадр");
        MODEL_CLUSTERS.set(false);
        let without = render_headless(&options, &scene).expect("кадр");
        FRAMES.set(0);
        MODEL_CLUSTERS.set(true);
        MODEL_OCCLUSION.set(true);
        TRIANGLES.set(false);
        let differ = with
            .image
            .rgba
            .chunks_exact(4)
            .zip(without.image.rgba.chunks_exact(4))
            .filter(|(x, y)| x != y)
            .count();
        let clusters = with
            .space_stats
            .and_then(|s| s.model_clusters)
            .expect("кадр шёл с кусочками");
        eprintln!(
            "«треугольники» {triangles}, отсев закрытых {occlusion}: {clusters:?}, \
             пикселей отличается {differ}"
        );
        assert_eq!(clusters.occlusion, occlusion);
        if hidden && occlusion {
            assert!(clusters.hidden > 0, "закрытые стеной куски нарисованы");
        }
        assert!(clusters.seen > 0 && clusters.seen + clusters.hidden <= clusters.checked);
        assert!(clusters.checked > 0 && clusters.total > 0);
        assert!(
            without.space_stats.and_then(|s| s.model_clusters).is_none(),
            "без кусочков счётчиков нет"
        );
        assert_eq!(differ, 0, "кадр с кусочками другой");
    }
    assert_eq!(validation_error_count(), errors, "ошибки валидации");
}

/// Вид на полую коробку сбоку (как эталон space-hollow-side-2s).
fn hollow_side() -> HeadlessScene {
    let space = include_str!("../../../../scenes/3d/space.rspace").replacen(
        "version: 1,",
        "version: 1,\n    camera: Some((eye: (4.9, 0.9, 3.3), look_at: (3.4, 0.6, 2.6))),",
        1,
    );
    HeadlessScene {
        width: 640,
        height: 360,
        time: 2.0,
        shader_error: false,
        scene: DemoScene::Space,
        msaa: Msaa::Off,
        perceptual_edges: false,
        fill: reyvec_gpu::FillMode::default(),
        zoom: false,
        files: reyvec_gpu::UserFiles {
            space: Some(space.into()),
            ..Default::default()
        },
    }
}

/// Вид на полую коробку спереди сверху: её низ касается пола наклонной линией (камера
/// со снимка Романа, 7.11).
fn hollow_contact(width: u32, height: u32) -> HeadlessScene {
    let space = include_str!("../../../../scenes/3d/space.rspace").replacen(
        "version: 1,",
        "version: 1,\n    camera: Some((eye: (4.4, 1.1, 4.7), look_at: (3.4, 0.4, 2.6))),",
        1,
    );
    let mut scene = hollow_side();
    scene.width = width;
    scene.height = height;
    scene.files.space = Some(space.into());
    scene
}

/// Отдельных тёмных точек: пиксель темнее соседей сверху и снизу (через один — на 60
/// ступеней, рядом — на 20).
fn dark_dots(image: &FrameImage) -> usize {
    let (w, h) = (image.width as usize, image.height as usize);
    let light = |x: usize, y: usize| {
        let i = (y * w + x) * 4;
        i32::from(*image.rgba[i..i + 3].iter().max().unwrap_or(&0))
    };
    let mut dots = 0;
    for y in 2..h - 2 {
        for x in 0..w {
            let l = light(x, y);
            if light(x, y - 2) > l + 60
                && light(x, y + 2) > l + 60
                && light(x, y - 1) > l + 20
                && light(x, y + 1) > l + 20
            {
                dots += 1;
            }
        }
    }
    dots
}

/// Убирает из снимка неподвижную фигуру у стола в комнате (ближайшую к точке
/// (−0,45; −0,45)): как будто её убрали из файла сцены.
fn remove_still_near_table(scene: &mut reyvec_frame::Scene) {
    let mut dynamic = 0u32;
    let mut best: Option<(usize, f64)> = None;
    for (i, item) in scene.items.iter().enumerate() {
        match item {
            SceneItem::BeginDynamic => dynamic += 1,
            SceneItem::EndDynamic => dynamic = dynamic.saturating_sub(1),
            SceneItem::Shape(instance) if dynamic == 0 => {
                let t = instance.transform.translation();
                let d = (t.x + 0.45).hypot(t.y + 0.45);
                if best.is_none_or(|(_, b)| d < b) {
                    best = Some((i, d));
                }
            }
            _ => {}
        }
    }
    if let Some((i, _)) = best {
        scene.items.remove(i);
    }
}

fn stats_objects(f: &HeadlessImage) -> u32 {
    f.space_stats.map_or(0, |s| s.objects)
}

/// Счётчики краёв (8.11а) сходятся: причины в сумме дают все пиксели края, почти
/// невидимых не больше, чем краёв с соседом (у краёв моделей соседа нет).
fn assert_edge_kinds(k: &reyvec_gpu::EdgeCounts, edge_pixels: u64, name: &str) {
    assert_eq!(k.pixels, edge_pixels, "{name}: {k:?}");
    assert_eq!(
        k.mesh + k.sky + k.material + k.normal + k.depth,
        k.pixels,
        "{name}: {k:?}"
    );
    assert!(k.faint2 <= k.faint8, "{name}: {k:?}");
    assert!(k.faint8 <= k.pixels - k.mesh, "{name}: {k:?}");
}

/// Пикселей, отличающихся больше чем на 2 ступени, наибольшая разница канала и
/// средняя разница.
fn image_diff(a: &FrameImage, b: &FrameImage) -> (usize, u8, f64) {
    let (mut changed, mut worst, mut sum) = (0, 0, 0u64);
    for (a, b) in a.rgba.chunks(4).zip(b.rgba.chunks(4)) {
        let d = a
            .iter()
            .zip(b)
            .map(|(x, y)| x.abs_diff(*y))
            .max()
            .unwrap_or(0);
        worst = worst.max(d);
        sum += u64::from(d);
        if d > 2 {
            changed += 1;
        }
    }
    (changed, worst, sum as f64 / (a.rgba.len() / 4) as f64)
}
