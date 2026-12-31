//! Правки уровня 3D в редакторе: кадр после правки равен свежему, шарик лампы без тени.

use super::*;

/// Перенос куба в редакторе уровня 3D (жалоба Романа 2026-12-28): кадр после правки
/// файла (и после смены сцены) тот же, что у свежего окна с новым файлом: от прошлой
/// сцены на видеокарте ничего не остаётся.
#[test]
#[ignore = "нужен драйвер Vulkan"]
fn edited_level_frame_matches_fresh() {
    let options = GpuOptions {
        validation: true,
        gpu: None,
    };
    let scene = cube_level(cube_level_text(1.2, 0.08));
    let errors = validation_error_count();
    let fresh = render_headless(&options, &scene).expect("кадр с новым файлом");
    let before: [&'static str; 2] = [
        cube_level_text(-1.2, 0.08).leak(),
        include_str!("../../../../scenes/3d/space.rspace"),
    ];
    for (k, text) in before.into_iter().enumerate() {
        SPACE_BEFORE.set(Some(text));
        let edited = render_headless(&options, &scene);
        SPACE_BEFORE.set(None);
        let edited = edited.expect("кадр после правки");
        let (changed, worst, _) = image_diff(&fresh.image, &edited.image);
        assert_eq!(
            changed, 0,
            "правка {k}: отличаются {changed} пикселей (до {worst})"
        );
    }
    assert_eq!(validation_error_count(), errors, "ошибки валидации");
}

/// Шарик лампы не роняет тень от неба (найдено при разборе той же жалобы): пол вокруг
/// начала координат с шариком и без него одинаковый. Раньше там лежало тёмное пятно,
/// похожее на тень куба, который оттуда унесли.
#[test]
#[ignore = "нужен драйвер Vulkan"]
fn lamp_bulb_casts_no_shadow() {
    let options = GpuOptions {
        validation: true,
        gpu: None,
    };
    let errors = validation_error_count();
    let with = render_headless(&options, &cube_level(cube_level_text(1.2, 0.08))).expect("кадр");
    let without = render_headless(&options, &cube_level(cube_level_text(1.2, 0.0))).expect("кадр");
    // Пол у начала координат (там пятно и было), далеко от шарика и его ореола.
    let mut worst = 0u8;
    for y in 95..125 {
        for x in 115..165 {
            let (a, b) = (with.image.pixel(x, y), without.image.pixel(x, y));
            for c in 0..3 {
                worst = worst.max(a[c].abs_diff(b[c]));
            }
        }
    }
    assert!(worst <= 2, "шарик лампы затеняет пол: разница {worst}");
    assert_eq!(validation_error_count(), errors, "ошибки валидации");
}

/// Уровень, как «новая сцена 3D» редактора: пол, куб в `x`, лампа с шариком `bulb`.
fn cube_level_text(x: f32, bulb: f32) -> String {
    format!(
        "(format: \"reyvec-space\", version: 1,
          camera: Some((eye: (3.0, 2.2, 4.0), look_at: (0.0, 0.5, 0.0))),
          materials: [
            (name: \"пол\", color: (0.18, 0.19, 0.21), grid: true),
            (name: \"глина\", color: (0.75, 0.55, 0.42)),
          ],
          lamps: [(at: (1.5, 2.5, 2.0), color: (1.0, 0.9, 0.75), power: 6.0, range: 8.0, bulb: {bulb})],
          objects: [
            (name: \"пол\", material: \"пол\", at: (0.0, -0.05, 0.0), shape: Box(size: (8.0, 0.1, 8.0))),
            (name: \"куб\", material: \"глина\", at: ({x}, 0.4, 0.0), shape: Box(size: (0.8, 0.8, 0.8))),
          ])"
    )
}

fn cube_level(text: String) -> HeadlessScene {
    HeadlessScene {
        width: 320,
        height: 180,
        time: 1.0,
        shader_error: false,
        scene: DemoScene::Space,
        msaa: Msaa::Off,
        perceptual_edges: false,
        fill: reyvec_gpu::FillMode::default(),
        zoom: false,
        files: reyvec_gpu::UserFiles {
            space: Some(text.into()),
            ..Default::default()
        },
    }
}
