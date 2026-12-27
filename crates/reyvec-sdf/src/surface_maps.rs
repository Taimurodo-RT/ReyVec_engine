//! Карты поверхности моделей из файлов (Мк.1): вырез по прозрачности и карта нормалей.
//! Эталон для проходов «полигоны 3D» (`mesh3d.slang`, `mesh_shadow.slang`): шейдер
//! повторяет эти функции строка в строку.
//!
//! Карта нормалей без касательных из файла: рамка «касательная — вторая касательная —
//! нормаль» точки собирается из того, как меняются место и точка текстуры к соседним
//! пикселям (рамка по производным, «cotangent frame» Шулера). Касательные в файле не
//! нужны, зеркальные развёртки (половина модели — отражение другой) получаются сами.

use glam::{Vec2, Vec3};

/// Видна ли точка с прозрачностью текстуры `alpha` (0…1) при пороге выреза `cut_byte`
/// (биты 8–15 слова флагов материала, порог × 255; 0 — без выреза). Как `cutout_keeps`
/// в `include/space.slang`.
pub fn cutout_keeps(alpha: f32, cut_byte: u32) -> bool {
    cut_byte == 0 || alpha >= cut_byte as f32 / 255.0
}

/// Нормаль точки с картой нормалей. `front` — нормаль вершин (лицевая сторона
/// треугольника, как в файле), `n` — она же, повёрнутая к камере (у листа, видимого с
/// изнанки, — обратная). `dp1`, `dp2` — изменение места точки к соседнему пикселю по x и
/// по y, `duv1`, `duv2` — то же у точки текстуры. `texel` — цвет карты нормалей (0…1,
/// как в картинке). Как `bumped_normal` в `mesh3d.slang`.
///
/// glTF: зелёный канал карты — «вверх по картинке», а `v` точки текстуры растёт вниз,
/// поэтому вторая касательная берётся против роста `v`. Рамка строится от лицевой
/// нормали: с изнанки меняется только нормаль, наклоны по x и y остаются (как у
/// three.js).
pub fn bumped_normal(
    front: Vec3,
    n: Vec3,
    dp1: Vec3,
    dp2: Vec3,
    duv1: Vec2,
    duv2: Vec2,
    texel: Vec3,
) -> Vec3 {
    let t = texel * 2.0 - Vec3::ONE;
    let dp2perp = dp2.cross(front);
    let dp1perp = front.cross(dp1);
    let tangent = dp2perp * duv1.x + dp1perp * duv2.x;
    let bitangent = dp2perp * duv1.y + dp1perp * duv2.y;
    let len = tangent.length_squared().max(bitangent.length_squared());
    if len.is_nan() || len <= 1e-30 {
        // Точки текстуры не меняются (у сетки их нет): карта не к чему приложить.
        return n;
    }
    // Рамка выходит умноженной на ориентацию соседей на поверхности: с изнанки или при
    // зеркальном экране — с обратным знаком. Знак возвращается по лицевой нормали.
    let det = front.dot(dp1.cross(dp2));
    let inv = len.sqrt().recip() * if det < 0.0 { -1.0 } else { 1.0 };
    let out = tangent * (inv * t.x) - bitangent * (inv * t.y) + n * t.z;
    let out = out.normalize_or_zero();
    if out == Vec3::ZERO { n } else { out }
}

/// Цвет 0…1 в байт sRGB (Мк.2), как `srgb8` в `include/space.slang`.
pub fn srgb8(c: f32) -> u32 {
    let c = c.clamp(0.0, 1.0);
    let s = if c <= 0.003_130_8 {
        c * 12.92
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    };
    (s * 255.0 + 0.5) as u32
}

/// Байт sRGB в линейный цвет (`unsrgb8`).
pub fn unsrgb8(b: u32) -> f32 {
    let s = (b & 0xff) as f32 / 255.0;
    if s <= 0.04045 {
        s / 12.92
    } else {
        ((s + 0.055) / 1.055).powf(2.4)
    }
}

/// Цвет полигона в слово картинки «цвет полигонов 3D» (Мк.2, `pack_tint`): цвет текстуры
/// по 8 бит sRGB и байт «шероховатость 5 бит, металл 3 бита».
pub fn pack_tint(tint: Vec3, rough: f32, metal: f32) -> u32 {
    let mr = (((rough.clamp(0.0, 1.0) * 31.0 + 0.5) as u32) << 3)
        | (metal.clamp(0.0, 1.0) * 7.0 + 0.5) as u32;
    srgb8(tint.x) | (srgb8(tint.y) << 8) | (srgb8(tint.z) << 16) | (mr << 24)
}

/// Обратно: цвет, шероховатость, металл (`unpack_rgb8`, `unpack_mr`).
pub fn unpack_tint(w: u32) -> (Vec3, f32, f32) {
    let c = Vec3::new(unsrgb8(w), unsrgb8(w >> 8), unsrgb8(w >> 16));
    (
        c,
        ((w >> 27) & 31) as f32 / 31.0,
        ((w >> 24) & 7) as f32 / 7.0,
    )
}

/// Доля отражения стекла (Мк.3) при косинусе `cos_view` между нормалью и взглядом
/// (приближение Шлика): в лоб `f0`, вскользь — до 1.
pub fn glass_fresnel(f0: f32, cos_view: f32) -> f32 {
    let k = 1.0 - cos_view.clamp(0.0, 1.0);
    let k2 = k * k;
    f0 + (1.0 - f0) * (k2 * k2 * k)
}

/// Во сколько раз гаснет (и каким цветом красится) то, что видно сквозь стекло (Мк.3):
/// пустая доля покрытия пропускает всё, сама поверхность — то, что не отразилось, долю
/// `transmission`, окрашенную её цветом.
pub fn glass_through(color: Vec3, alpha: f32, transmission: f32, fresnel: f32) -> Vec3 {
    Vec3::splat(1.0 - alpha) + color * (alpha * (1.0 - fresnel) * transmission)
}

/// Свой свет стекла (Мк.3): отражение окружения `env` по Френелю и рассеянный свет
/// `diffuse` (цвет × освещение) непропускающей доли поверхности, всё — на покрытие.
pub fn glass_own(env: Vec3, diffuse: Vec3, alpha: f32, transmission: f32, fresnel: f32) -> Vec3 {
    (env * fresnel + diffuse * ((1.0 - fresnel) * (1.0 - transmission))) * alpha
}

#[cfg(test)]
mod tests {
    #[test]
    fn tint_round_trip() {
        // Белый без картинки шероховатости — все единицы (как MESH_TINT_NONE).
        assert_eq!(pack_tint(Vec3::ONE, 1.0, 1.0), 0xffff_ffff);
        let (c, r, m) = unpack_tint(pack_tint(Vec3::new(0.2, 0.5, 0.04), 0.3, 1.0));
        assert!(
            (c - Vec3::new(0.2, 0.5, 0.04)).abs().max_element() < 0.01,
            "{c}"
        );
        assert!((r - 0.3).abs() <= 0.5 / 31.0 + 1e-6, "{r}");
        assert_eq!(m, 1.0);
        let (_, r, m) = unpack_tint(pack_tint(Vec3::ZERO, 0.0, 0.0));
        assert_eq!((r, m), (0.0, 0.0));
    }

    use super::*;

    /// Плоскость z = 0, лицом к +Z; u растёт вправо (+x), v вниз (−y), как у картинки
    /// на стене. Соседние пиксели — по двум направлениям `a` и `b` в плоскости.
    fn wall(texel: Vec3, a: Vec2, b: Vec2, back: bool) -> Vec3 {
        let dp = |d: Vec2| Vec3::new(d.x, d.y, 0.0);
        let uv = |d: Vec2| Vec2::new(d.x, -d.y) * 0.5;
        let front = Vec3::Z;
        let n = if back { -front } else { front };
        bumped_normal(front, n, dp(a), dp(b), uv(a), uv(b), texel)
    }

    const FLAT: Vec3 = Vec3::new(0.5, 0.5, 1.0);

    #[test]
    fn flat_map_keeps_the_normal() {
        let n = wall(FLAT, Vec2::X, Vec2::Y, false);
        assert!((n - Vec3::Z).length() < 1e-5, "{n}");
    }

    #[test]
    fn green_tilts_up_red_tilts_right() {
        // Зелёный больше половины — «вверх по картинке», то есть к +y стены.
        let up = wall(Vec3::new(0.5, 0.9, 0.7), Vec2::X, Vec2::Y, false);
        assert!(up.y > 0.3 && up.x.abs() < 1e-5 && up.z > 0.0, "{up}");
        let right = wall(Vec3::new(0.9, 0.5, 0.7), Vec2::X, Vec2::Y, false);
        assert!(right.x > 0.3 && right.y.abs() < 1e-5, "{right}");
    }

    #[test]
    fn screen_directions_do_not_matter() {
        // Рамка — по существу, не по осям экрана: повёрнутые и растянутые соседи дают то же.
        let texel = Vec3::new(0.7, 0.3, 0.8);
        let base = wall(texel, Vec2::X, Vec2::Y, false);
        let turned = wall(texel, Vec2::new(0.6, 0.8), Vec2::new(-2.0, 1.5), false);
        assert!((base - turned).length() < 1e-4, "{base} {turned}");
        // Порядок соседей (зеркальный экран) тоже не важен.
        let swapped = wall(texel, Vec2::Y, Vec2::X, false);
        assert!((base - swapped).length() < 1e-4, "{base} {swapped}");
    }

    #[test]
    fn mirrored_uv_mirrors_the_tilt() {
        // Зеркальная развёртка: u растёт влево. Красный наклоняет к росту u — влево.
        let dp = |d: Vec2| Vec3::new(d.x, d.y, 0.0);
        let uv = |d: Vec2| Vec2::new(-d.x, -d.y);
        let (a, b) = (Vec2::X, Vec2::Y);
        let n = bumped_normal(
            Vec3::Z,
            Vec3::Z,
            dp(a),
            dp(b),
            uv(a),
            uv(b),
            Vec3::new(0.9, 0.5, 0.7),
        );
        assert!(n.x < -0.3, "{n}");
    }

    #[test]
    fn back_side_keeps_the_tilt() {
        // Лист с изнанки: нормаль к камере (−Z), наклон по картинке тот же.
        let n = wall(Vec3::new(0.5, 0.9, 0.7), Vec2::X, Vec2::Y, true);
        assert!(n.z < 0.0 && n.y > 0.3, "{n}");
        // С изнанки экран видит поверхность зеркально: соседи идут в обратном порядке.
        let m = wall(Vec3::new(0.5, 0.9, 0.7), Vec2::Y, Vec2::X, true);
        assert!((m - n).length() < 1e-5, "{m} {n}");
    }

    #[test]
    fn no_uv_change_keeps_the_normal() {
        let n = bumped_normal(
            Vec3::Z,
            Vec3::Z,
            Vec3::X,
            Vec3::Y,
            Vec2::ZERO,
            Vec2::ZERO,
            Vec3::new(1.0, 0.0, 0.5),
        );
        assert_eq!(n, Vec3::Z);
    }

    #[test]
    fn cutout_threshold() {
        assert!(cutout_keeps(0.0, 0));
        assert!(!cutout_keeps(0.49, 128));
        assert!(cutout_keeps(0.51, 128));
        assert!(cutout_keeps(1.0, 255));
    }

    /// Мк.3: свет не берётся из ниоткуда — пропущенное плюс отражённое и рассеянное у
    /// белого стекла под белым светом не больше 1, а чистое стекло в лоб пропускает 96 %.
    #[test]
    fn glass_keeps_light_in_balance() {
        let white = Vec3::ONE;
        for alpha in [0.0, 0.3, 1.0] {
            for t in [0.0, 0.5, 1.0] {
                for cos in [0.0, 0.2, 0.7, 1.0] {
                    let f = glass_fresnel(0.04, cos);
                    let total =
                        glass_through(white, alpha, t, f) + glass_own(white, white, alpha, t, f);
                    assert!(
                        total.max_element() <= 1.0 + 1e-5,
                        "{alpha} {t} {cos}: {total}"
                    );
                    assert!(
                        total.min_element() >= 1.0 - 1e-5,
                        "{alpha} {t} {cos}: {total}"
                    );
                }
            }
        }
        let f = glass_fresnel(0.04, 1.0);
        assert!((f - 0.04).abs() < 1e-6);
        assert_eq!(glass_fresnel(0.04, 0.0), 1.0);
        let through = glass_through(white, 1.0, 1.0, f);
        assert!((through.x - 0.96).abs() < 1e-5);
        // Зелёное стекло пропускает зелёный, красный гасит.
        let green = glass_through(Vec3::new(0.1, 0.9, 0.2), 1.0, 1.0, f);
        assert!(green.y > 0.8 && green.x < 0.15, "{green}");
        // BLEND без пропускания — обычное наложение: сквозь видно 1 − покрытие.
        assert!((glass_through(white, 0.25, 0.0, 0.0).x - 0.75).abs() < 1e-6);
    }
}
