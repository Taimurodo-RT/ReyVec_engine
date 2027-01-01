//! Отсев по взгляду (`reyvec_space_draw::view3d`) на настоящей сцене из файла: картинка
//! та же, что без отсева. Здесь, а не рядом с отсевом: нужен разбор файла сцены (Ар.5д).

use crate::SpaceScene;
use crate::view3d::*;
use glam::Vec3;
use reyvec_sdf::Camera3D;
use reyvec_sdf::shape3d::{Lamp3, Program, SHADOW_LAMPS, compile};
use reyvec_space_draw::SpaceFrame;

/// Лучи глаза и тени от солнца и ламп по урезанной сцене дают ровно то же, что по
/// полной: отсев картинку не меняет.
#[test]
fn culling_keeps_the_picture() {
    let text = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../scenes/3d/stress.rspace"
    ))
    .unwrap();
    let scene = SpaceScene::parse(&text).unwrap();
    let aspect = 16.0 / 9.0;
    let cameras = [
        scene.home_camera(),
        Camera3D::looking_at(Vec3::new(-3.0, 1.5, 2.0), Vec3::new(4.0, 0.5, -3.0)),
        Camera3D::looking_at(Vec3::new(0.0, 12.0, 0.5), Vec3::new(0.0, 0.0, 0.0)),
        Camera3D::looking_at(Vec3::new(8.0, 0.6, 8.0), Vec3::new(9.0, 0.5, 12.0)),
    ];
    let mut culled_any = false;
    for (k, cam) in cameras.iter().enumerate() {
        let full = scene.frame(1.3);
        let mut part = scene.frame(1.3);
        let stats = cull_frame(
            &mut part,
            cam.view_proj(aspect),
            Some(reyvec_space_draw::view3d::SUN),
            &[],
        );
        culled_any |= stats.kept < stats.total;
        let progs = |f: &SpaceFrame| -> Vec<Program> {
            f.shapes.iter().map(|s| compile(s).unwrap()).collect()
        };
        let (a, b) = (progs(&full), progs(&part));
        let lamps: Vec<Lamp3> = full.lamps.iter().take(SHADOW_LAMPS).copied().collect();
        for y in 0..9 {
            for x in 0..16 {
                let s = [(x as f32 + 0.5) / 8.0 - 1.0, 1.0 - (y as f32 + 0.5) / 4.5];
                let (o, d) = cam.ray(s, aspect);
                let (ta, tb) = (march(&a, o, d), march(&b, o, d));
                assert_eq!(ta.is_some(), tb.is_some(), "камера {k}, точка {x},{y}");
                let (Some(ta), Some(tb)) = (ta, tb) else {
                    continue;
                };
                assert!((ta - tb).abs() < 1e-3, "камера {k}, {x},{y}: {ta} и {tb}");
                let p = o + d * ta;
                let n = normal(&a, p);
                let from = p + n * 0.02;
                let mut lights = vec![(SUN, SUN_FAR, SUN_HARDNESS)];
                // Лампы — как в шейдере: луч тени только там, где свет лампы виден.
                for l in &lamps {
                    let to = Vec3::from(l.at) - from;
                    let dir = to.normalize();
                    if reyvec_sdf::shape3d::lamp_falloff(l, to.length()) * n.dot(dir) > 0.003 {
                        lights.push((dir, to.length() - 0.35, LAMP_HARDNESS));
                    }
                }
                for (dir, far, hard) in lights {
                    if n.dot(dir) <= 0.0 || far <= 0.0 {
                        continue;
                    }
                    let (sa, sb) = (
                        shadow(&a, from, dir, far, hard),
                        shadow(&b, from, dir, far, hard),
                    );
                    // Шаги луча тени у отсеянных объектов были короче, точки полутени
                    // берутся чуть иначе: разница — доли процента.
                    assert!(
                        (sa - sb).abs() < 0.02,
                        "камера {k}, {x},{y}: тень {sa} и {sb}"
                    );
                }
                // Затенение в углах.
                for q in ao_probes(from, n) {
                    let (na, nb) = (near(&a, q).min(AO_REACH), near(&b, q).min(AO_REACH));
                    assert!(
                        (na - nb).abs() < 1e-4,
                        "камера {k}, {x},{y}: углы {na} и {nb}"
                    );
                }
            }
        }
    }
    assert!(culled_any, "хоть с одной камеры что-то должно отсеяться");
}

/// Точки проб затенения в углах, как в `ambient_occlusion` (shadow3d.slang).
fn ao_probes(p: Vec3, n: Vec3) -> Vec<Vec3> {
    let s = if n.z >= 0.0 { 1.0 } else { -1.0 };
    let a = -1.0 / (s + n.z);
    let b = n.x * n.y * a;
    let t1 = Vec3::new(1.0 + s * n.x * n.x * a, s * b, -s * n.x);
    let t2 = Vec3::new(b, s + n.y * n.y * a, -n.y);
    let mut probes: Vec<Vec3> = [0.04, 0.16, 0.4].iter().map(|h| p + n * *h).collect();
    for side in [t1, t2, -t1, -t2] {
        let dir = (n + 0.9 * side).normalize();
        probes.extend([0.16, 0.4].iter().map(|h| p + dir * *h));
    }
    probes
}

fn near(objs: &[Program], p: Vec3) -> f32 {
    objs.iter()
        .map(|o| o.distance(p).0)
        .fold(f32::INFINITY, f32::min)
}

fn march(objs: &[Program], o: Vec3, d: Vec3) -> Option<f32> {
    let mut t = 0.0;
    for _ in 0..256 {
        let r = near(objs, o + d * t);
        if r < 1e-3 {
            return Some(t);
        }
        t += r;
        if t > 200.0 {
            break;
        }
    }
    None
}

fn normal(objs: &[Program], p: Vec3) -> Vec3 {
    let e = 1e-3;
    let g = |v: Vec3| near(objs, p + v * e) - near(objs, p - v * e);
    Vec3::new(g(Vec3::X), g(Vec3::Y), g(Vec3::Z)).normalize_or(Vec3::Y)
}

fn shadow(objs: &[Program], from: Vec3, dir: Vec3, far: f32, k: f32) -> f32 {
    let mut light = 1.0f32;
    let mut t = 0.02;
    while t < far {
        let h = near(objs, from + dir * t);
        light = light.min(k * h / t);
        if light < 1e-3 {
            return 0.0;
        }
        t += h.clamp(0.02, 1.0);
    }
    light.clamp(0.0, 1.0)
}
