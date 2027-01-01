//! Комнаты за окнами из `scenes/3d/rooms` (ФИ.2): читаются, снимаются на процессоре.

use std::path::{Path, PathBuf};

use glam::{Vec2, Vec3};
use reyvec_interior::Scene;
use reyvec_space::interiors::SdfRoom;
use reyvec_space::space_file::SpaceScene;

fn rooms_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scenes/3d/rooms")
}

fn load(name: &str) -> SdfRoom {
    let path = rooms_dir().join(name);
    let text = std::fs::read_to_string(&path).expect("файл комнаты");
    let scene = SpaceScene::parse_in(&text, path.parent()).expect("сцена комнаты");
    SdfRoom::from_scene(&scene).expect("комната")
}

/// Уровень-образец: все окна нашли свои комнаты, каждый файл комнаты прочитан один раз и
/// попал в список файлов, за которыми следит хозяин.
#[test]
fn level_windows_find_their_rooms() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scenes/3d/interery.rspace");
    let text = std::fs::read_to_string(&path).expect("файл уровня");
    let scene = SpaceScene::parse_in(&text, path.parent()).expect("уровень");
    assert_eq!(scene.interiors.len(), 160 + 4 + 140);
    for w in &scene.interiors {
        assert!(
            w.room.is_ok(),
            "{}: {:?}",
            w.entry.room,
            w.room.as_ref().err()
        );
    }
    let rooms: Vec<_> = scene
        .model_files
        .iter()
        .filter(|f| f.to_string_lossy().contains("rooms"))
        .collect();
    assert_eq!(rooms.len(), 3, "{rooms:?}");
    let draws = reyvec_space::interiors::draws(&scene.interiors, &[]);
    assert_eq!(draws.len(), scene.interiors.len());
    // Дом Б повёрнут: вглубь — к +z.
    let last = draws.last().unwrap();
    assert!((last.up.cross(last.right) - Vec3::Z).length() < 1e-4);
    assert!(draws.iter().all(|d| d.bake.is_none()));
}

#[test]
fn rooms_read_and_see_inside() {
    for name in [
        "kvartira-gostinaya.rspace",
        "kvartira-spalnya.rspace",
        "magazin-knigi.rspace",
    ] {
        let room = load(name);
        let e = *room.entry();
        // Луч через середину окна прямо вглубь во что-то попадает внутри коробки и не
        // чёрный (свет ламп доходит).
        let mid = e.pane().min + e.pane().size * 0.5;
        let (c, z) = room.look(Vec3::new(mid.x, mid.y, 0.0), Vec3::Z);
        let z = z.unwrap_or_else(|| panic!("{name}: луч никуда не попал"));
        assert!(z > 0.1 && z <= e.size[2] + 0.01, "{name}: глубина {z}");
        assert!(c.max_element() > 0.02, "{name}: темно ({c})");
        let _ = Vec2::ZERO;
    }
}

/// Картинки для глаз: снимок коробки и средний из 25 снимков каждой комнаты.
#[test]
#[ignore = "картинки для глаз: REYVEC_INTERIOR_OUT=папка"]
fn room_pictures() {
    let out = PathBuf::from(std::env::var("REYVEC_INTERIOR_OUT").expect("REYVEC_INTERIOR_OUT"));
    std::fs::create_dir_all(&out).unwrap();
    for name in [
        "kvartira-gostinaya.rspace",
        "kvartira-spalnya.rspace",
        "magazin-knigi.rspace",
    ] {
        let room = load(name);
        let e = *room.entry();
        let t = std::time::Instant::now();
        let bake = reyvec_interior::pack::bake_room(&room, e.pane(), e.eye(), e.view(), 256);
        eprintln!(
            "{name}: {:.2} с, {} байт",
            t.elapsed().as_secs_f32(),
            bake.bytes()
        );
        let photo = &bake.photo.unpacked()[0];
        image::save_buffer(
            out.join(format!("{name}-korobka.png")),
            photo,
            256,
            256,
            image::ColorType::Rgba8,
        )
        .unwrap();
        let views = &bake.views.color.unpacked()[0];
        let [w, h] = bake.views.view;
        let mut mid = Vec::new();
        for y in 0..h {
            let at = (((2 * h + y) * 5 * w + 2 * w) * 4) as usize;
            mid.extend_from_slice(&views[at..at + (w * 4) as usize]);
        }
        image::save_buffer(
            out.join(format!("{name}-snimok.png")),
            &mid,
            w,
            h,
            image::ColorType::Rgba8,
        )
        .unwrap();
    }
}
