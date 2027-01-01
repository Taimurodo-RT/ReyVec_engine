//! Проверка способов против прямого луча по комнате: снимки + расчёт точки окна должны
//! давать почти то же, что честная комната.

use glam::{Vec2, Vec3};
use reyvec_interior::bake::{box_atlas, tone, views};
use reyvec_interior::facade::{APARTMENT, APARTMENT_EYE, APARTMENT_PANE};
use reyvec_interior::pack::{pack_views, unpack_views};
use reyvec_interior::sample::{Pane, box_color_atlas, pane_point, views_color};
use reyvec_interior::{KX, KY, Room, Views};

/// Честный цвет: луч по самой комнате (как снимок, со сжатием яркости).
fn truth(room: &Room, pane: Pane, u: Vec2, dir: Vec3) -> Vec3 {
    tone(room.radiance(pane_point(pane, u), dir).0)
}

/// Направление из глаза `eye` (метры комнаты, z < 0) в точку окна `u`.
fn dir_from(eye: Vec3, pane: Pane, u: Vec2) -> Vec3 {
    let p = pane_point(pane, u);
    let d = p - eye;
    d / d.z
}

fn diff(a: Vec3, b: Vec3) -> f32 {
    (a - b).abs().max_element()
}

/// Цвет снимка после 8 бит и обратно (то, что видит видеокарта).
fn quantised(c: Vec3) -> Vec3 {
    use reyvec_interior::bake::{srgb_byte, srgb_value};
    Vec3::new(
        srgb_value(srgb_byte(c.x)),
        srgb_value(srgb_byte(c.y)),
        srgb_value(srgb_byte(c.z)),
    )
}

#[test]
fn empty_box_matches_room_from_any_eye() {
    // Пустая комната и есть коробка: коробка верна с любой точки.
    let mut room = Room::apartment(Vec3::new(3.0, 3.0, 4.0), 4);
    room.blocks.clear();
    room.lamps.clear();
    room.ambient = Vec3::splat(0.8);
    let atlas = box_atlas(std::slice::from_ref(&room), [256, 256], 1);
    let pane = Pane {
        min: Vec2::new(0.8, 0.9),
        size: Vec2::new(1.4, 1.6),
    };
    let mut worst = 0.0f32;
    let mut total = 0.0;
    let mut n = 0;
    for eye in [
        Vec3::new(1.5, 1.7, -3.0),
        Vec3::new(-4.0, 1.0, -2.0),
        Vec3::new(6.0, 5.0, -1.5),
    ] {
        for i in 0..20 {
            for j in 0..20 {
                let u = Vec2::new((i as f32 + 0.5) / 20.0, (j as f32 + 0.5) / 20.0);
                let dir = dir_from(eye, pane, u);
                let got = box_color_atlas(&atlas, 0, room.size, pane, u, dir);
                let want = truth(&room, pane, u, dir);
                let e = diff(got, want);
                // Шов досок и стыки стен: точка рядом с краем — смесь соседних точек.
                worst = worst.max(e);
                total += e;
                n += 1;
            }
        }
    }
    let mean = total / n as f32;
    assert!(mean < 0.02, "средняя ошибка {mean}, худшая {worst}");
}

#[test]
fn box_from_photo_eye_is_the_photo() {
    // С точки съёмки коробка повторяет снимок и с мебелью.
    let room = Room::apartment(Vec3::new(3.0, 3.0, 4.0), 9);
    let atlas = box_atlas(std::slice::from_ref(&room), [128, 128], 1);
    let pane = Pane::whole(room.size);
    let eye = Vec3::new(1.5, 1.5, -4.0);
    for (x, y) in [(10u32, 20u32), (64, 64), (100, 7), (3, 120)] {
        let u = Vec2::new((x as f32 + 0.5) / 128.0, (y as f32 + 0.5) / 128.0);
        let dir = dir_from(eye, pane, u);
        let got = box_color_atlas(&atlas, 0, room.size, pane, u, dir);
        let want = quantised(truth(&room, pane, u, dir));
        assert!(diff(got, want) < 1e-3, "{x},{y}: {got} против {want}");
    }
}

#[test]
fn views_repeat_their_own_shots() {
    // Глаз ровно в точке съёмки: восстановление даёт тот самый снимок.
    let room = Room::shop(Vec3::new(3.656, 2.897, 6.38), 5);
    let v = views(&room, Pane::whole(room.size), room.size.z, [96, 76]);
    let pane = Pane::whole(room.size);
    let mut bad = 0;
    for (ix, iy) in [(2usize, 2usize), (0, 1), (4, 3)] {
        let k = Vec2::new(KX[ix], KY[iy]);
        let eye = Vec3::new(
            (0.5 - k.x) * room.size.x,
            (1.0 - (0.5 - k.y)) * room.size.y,
            -room.size.z,
        );
        for (x, y) in [(10u32, 10u32), (48, 38), (90, 70), (30, 60)] {
            let u = Vec2::new((x as f32 + 0.5) / 96.0, (y as f32 + 0.5) / 76.0);
            let dir = dir_from(eye, pane, u);
            let got = views_color(&v, u, dir);
            let want = quantised(truth(&room, pane, u, dir));
            if diff(got.color, want) > 0.02 {
                bad += 1;
            }
        }
    }
    assert!(bad <= 1, "{bad} из 12 точек не совпали со своим снимком");
}

/// Глаз между точками съёмки: доля точек с верным цветом и с верной глубиной.
fn between_shots(room: &Room, v: &Views, eye: Vec3) -> (f32, f32) {
    let pane = v.pane;
    let mut good = 0;
    let mut depth_ok = 0;
    let n = 40 * 32;
    for i in 0..40 {
        for j in 0..32 {
            let u = Vec2::new((i as f32 + 0.5) / 40.0, (j as f32 + 0.5) / 32.0);
            let dir = dir_from(eye, pane, u);
            let got = views_color(v, u, dir);
            let want = truth(room, pane, u, dir);
            if diff(got.color, want) < 0.08 {
                good += 1;
            }
            let z = room.trace(pane_point(pane, u), dir).map_or(0.0, |h| h.at.z);
            if (got.z - z).abs() < 0.1 {
                depth_ok += 1;
            }
        }
    }
    (good as f32 / n as f32, depth_ok as f32 / n as f32)
}

const SHOP_EYES: [Vec3; 4] = [
    Vec3::new(2.4, 1.6, -2.0),
    Vec3::new(-1.0, 1.7, -3.5),
    Vec3::new(4.5, 1.2, -1.2),
    Vec3::new(-3.0, 1.7, -1.0),
];

#[test]
fn views_close_to_room_between_shots() {
    // Глаз между точками съёмки: большая часть точек как у честной комнаты, а глубина
    // найдена почти везде верно. Ошибки — у краёв предметов (их видно не со всех точек).
    let room = Room::shop(Vec3::new(3.656, 2.897, 6.38), 5);
    let v = views(&room, Pane::whole(room.size), room.size.z, [160, 128]);
    for eye in SHOP_EYES {
        let (good, depth_ok) = between_shots(&room, &v, eye);
        assert!(good > 0.85, "глаз {eye}: цвет верен у {good}");
        assert!(depth_ok > 0.9, "глаз {eye}: глубина верна у {depth_ok}");
    }
}

#[test]
fn packed_views_close_to_room() {
    // То же по сжатым снимкам (BC7 цвет, BC4 глубина) — то, что читает видеокарта.
    let room = Room::shop(Vec3::new(3.656, 2.897, 6.38), 5);
    let raw = views(&room, Pane::whole(room.size), room.size.z, [160, 128]);
    let v = unpack_views(&pack_views(&raw), &raw);
    for eye in SHOP_EYES {
        let (good, depth_ok) = between_shots(&room, &v, eye);
        // Сжатие BC7 портит края корешков книг: верных точек на 1 % меньше.
        assert!(good > 0.84, "глаз {eye}: цвет верен у {good}");
        assert!(depth_ok > 0.9, "глаз {eye}: глубина верна у {depth_ok}");
    }
}

#[test]
fn apartment_views_through_small_window() {
    // Окно квартиры меньше стены: снимки через него, комната за ним шире окна. Глаз с
    // улицы — сбоку, снизу и почти в упор.
    let room = Room::apartment(APARTMENT, 18);
    let raw = views(&room, APARTMENT_PANE, APARTMENT_EYE, [120, 136]);
    let packed = unpack_views(&pack_views(&raw), &raw);
    for eye in [
        Vec3::new(1.5, 1.7, -3.0),
        Vec3::new(-2.0, 1.2, -2.5),
        Vec3::new(4.0, 0.2, -1.5),
        Vec3::new(1.2, 1.9, -0.8),
    ] {
        for (name, v) in [("снимки", &raw), ("сжатые", &packed)] {
            let (good, depth_ok) = between_shots(&room, v, eye);
            assert!(good > 0.85, "{name}, глаз {eye}: цвет верен у {good}");
            assert!(
                depth_ok > 0.9,
                "{name}, глаз {eye}: глубина верна у {depth_ok}"
            );
        }
    }
}

#[test]
fn box_loses_furniture_depth_views_keep_it() {
    // Сбоку коробка «рисует» мебель на стенах, а снимки — нет: у снимков ошибка меньше.
    let room = Room::shop(Vec3::new(3.656, 2.897, 6.38), 5);
    let v = views(&room, Pane::whole(room.size), room.size.z, [160, 128]);
    let atlas = box_atlas(std::slice::from_ref(&room), [256, 256], 1);
    let pane = Pane::whole(room.size);
    let eye = Vec3::new(-1.5, 1.6, -2.5);
    let (mut e_box, mut e_views) = (0.0, 0.0);
    for i in 0..40 {
        for j in 0..32 {
            let u = Vec2::new((i as f32 + 0.5) / 40.0, (j as f32 + 0.5) / 32.0);
            let dir = dir_from(eye, pane, u);
            let want = truth(&room, pane, u, dir);
            e_box += diff(box_color_atlas(&atlas, 0, room.size, pane, u, dir), want);
            e_views += diff(views_color(&v, u, dir).color, want);
        }
    }
    assert!(e_views < e_box * 0.6, "снимки {e_views}, коробка {e_box}");
}
