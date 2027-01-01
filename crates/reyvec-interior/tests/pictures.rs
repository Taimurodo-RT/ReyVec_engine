//! Картинки пробы на процессоре: витрина вблизи, сбоку и издалека, три способа рядом —
//! коробка, 25 снимков, честная комната. Не проверка, а снимок для глаз:
//!     REYVEC_INTERIOR_OUT=папка cargo test -p reyvec-interior --release --test pictures -- --ignored

use glam::{Vec2, Vec3};
use reyvec_interior::bake::{box_atlas, srgb_byte, tone, views};
use reyvec_interior::sample::{Pane, box_color_atlas, pane_point, views_color};
use reyvec_interior::{BoxAtlas, Room, Views};

const W: u32 = 360;
const H: u32 = 260;

/// Кадр камеры `eye` → `look` (метры комнаты витрины; стена фасада — z = 0). Вне
/// стекла — стена дома.
fn render(eye: Vec3, look: Vec3, color: &dyn Fn(Vec2, Vec3) -> Vec3, pane: Pane) -> Vec<Vec3> {
    let forward = (look - eye).normalize();
    let right = forward.cross(Vec3::Y).normalize();
    let up = right.cross(forward);
    let fov = (55f32.to_radians() * 0.5).tan();
    let mut out = Vec::with_capacity((W * H) as usize);
    for y in 0..H {
        for x in 0..W {
            let sx = ((x as f32 + 0.5) / W as f32 * 2.0 - 1.0) * fov * W as f32 / H as f32;
            let sy = (1.0 - (y as f32 + 0.5) / H as f32 * 2.0) * fov;
            let dir = (forward + right * sx + up * sy).normalize();
            if dir.z <= 1e-4 {
                out.push(Vec3::new(0.35, 0.42, 0.55));
                continue;
            }
            let t = -eye.z / dir.z;
            let p = eye + dir * t;
            let u = Vec2::new(
                (p.x - pane.min.x) / pane.size.x,
                1.0 - (p.y - pane.min.y) / pane.size.y,
            );
            let c = if (0.0..1.0).contains(&u.x) && (0.0..1.0).contains(&u.y) {
                color(u, dir / dir.z)
            } else if p.y < 0.0 {
                Vec3::splat(0.08)
            } else {
                // Стена дома: кирпичный цвет и рамка вокруг стекла.
                let edge = (u.x > -0.03 && u.x < 1.03 && u.y > -0.04 && u.y < 1.04) as u8;
                if edge == 1 {
                    Vec3::splat(0.05)
                } else {
                    Vec3::new(0.35, 0.18, 0.12)
                }
            };
            out.push(c);
        }
    }
    out
}

fn save(path: &std::path::Path, columns: &[Vec<Vec3>]) {
    let width = W * columns.len() as u32 + 4 * (columns.len() as u32 - 1);
    let mut bytes = vec![255u8; (width * H * 3) as usize];
    for (k, col) in columns.iter().enumerate() {
        let x0 = k as u32 * (W + 4);
        for y in 0..H {
            for x in 0..W {
                let c = col[(y * W + x) as usize];
                let i = ((y * width + x0 + x) * 3) as usize;
                bytes[i] = srgb_byte(c.x);
                bytes[i + 1] = srgb_byte(c.y);
                bytes[i + 2] = srgb_byte(c.z);
            }
        }
    }
    let file = std::fs::File::create(path).expect("файл картинки");
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), width, H);
    enc.set_color(png::ColorType::Rgb);
    enc.set_depth(png::BitDepth::Eight);
    enc.write_header()
        .and_then(|mut w| w.write_image_data(&bytes))
        .expect("запись png");
}

#[test]
#[ignore = "картинки для глаз: REYVEC_INTERIOR_OUT=папка"]
fn shop_window_three_ways() {
    let Some(dir) = std::env::var_os("REYVEC_INTERIOR_OUT") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).unwrap();
    let room = Room::shop(Vec3::new(3.656, 2.897, 6.38), 5);
    let started = std::time::Instant::now();
    let v: Views = views(&room, Pane::whole(room.size), room.size.z, [480, 384]);
    let atlas: BoxAtlas = box_atlas(std::slice::from_ref(&room), [512, 512], 1);
    eprintln!("запекание {:.2} с", started.elapsed().as_secs_f32());
    let pane = Pane::whole(room.size);
    let c = room.size * 0.5;
    for (name, eye, look) in [
        (
            "vblizi",
            Vec3::new(c.x + 0.3, 1.6, -1.6),
            Vec3::new(c.x, 1.3, 2.0),
        ),
        (
            "sboku",
            Vec3::new(-2.6, 1.7, -1.4),
            Vec3::new(c.x + 0.8, 1.3, 1.5),
        ),
        (
            "izdaleka",
            Vec3::new(c.x - 3.0, 2.2, -12.0),
            Vec3::new(c.x, 1.4, 0.0),
        ),
    ] {
        let boxed = render(
            eye,
            look,
            &|u, d| box_color_atlas(&atlas, 0, room.size, pane, u, d),
            pane,
        );
        let viewed = render(eye, look, &|u, d| views_color(&v, u, d).color, pane);
        let real = render(
            eye,
            look,
            &|u, d| tone(room.radiance(pane_point(pane, u), d).0),
            pane,
        );
        save(
            &dir.join(format!("vitrina-{name}.png")),
            &[boxed, viewed, real],
        );
    }
}
