//! Небо и солнце сцены «3D» (Кр.2, docs/roadmap/krasivaya-scena.md): солнце стоит там,
//! где сказано в файле сцены, небо считается по формуле ясного неба Preetham, Shirley,
//! Smits (1999, «A Practical Analytic Model for Daylight»), свет солнца проходит через
//! воздух и у горизонта желтеет и краснеет, свет неба на поверхность — из этого же неба
//! (сферические гармоники, 9 чисел на цвет), а не одним цветом.
//!
//! Включается полем `sky` файла сцены; без него сцена выглядит по-старому (солнце
//! `SUN_DEFAULT` в `space.slang`, небо — градиент, свет неба — один цвет). Всё, что
//! считает шейдер (`shaders/include/sky.slang`), сначала написано здесь.

use glam::Vec3;
use serde::{Deserialize, Serialize};

/// Небо в файле сцены: `sky: (sun_height: 25, sun_turn: 210, haze: 2.5, exposure: 1.0)`.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SkyEntry {
    /// Высота солнца над горизонтом, градусы (90 — в зените).
    #[serde(default = "default_height")]
    pub sun_height: f32,
    /// Откуда светит солнце, градусы по кругу: 0 — с +Z (из-за спины камеры, смотрящей
    /// вдоль −Z), 90 — с +X, 180 — с −Z, 270 — с −X.
    #[serde(default = "default_turn")]
    pub sun_turn: f32,
    /// Мутность воздуха (turbidity у Preetham): 2 — очень ясно, 3 — обычно, 6 — дымка.
    #[serde(default = "default_haze")]
    pub haze: f32,
    /// Выдержка: больше — светлее вся картинка (как у фотоаппарата).
    #[serde(default = "default_exposure")]
    pub exposure: f32,
    /// Цвет земли вокруг (для света снизу и неба под горизонтом), линейный.
    #[serde(default = "default_ground")]
    pub ground: [f32; 3],
}

fn default_height() -> f32 {
    35.0
}
fn default_turn() -> f32 {
    30.0
}
fn default_haze() -> f32 {
    2.8
}
fn default_exposure() -> f32 {
    1.0
}
fn default_ground() -> [f32; 3] {
    [0.12, 0.11, 0.10]
}

/// Слов в записи неба в буфере сцены (адрес — слово `shape3d::SCENE_SKY` заголовка).
pub const SKY_WORDS: usize = 64;

/// Яркость в единицах движка на 1 кд/м² (и освещённость на 1 лк, делённая на π): полдень
/// даёт свету солнца около 2,5 — вместе с выдержкой и переходом к белому (ACES) светлая
/// поверхность не пересвечена.
const UNITS: f32 = 0.08 / 1000.0;
/// Доля яркости неба по формуле: у Preetham небо ярче, чем на снимках ясного дня (свет
/// неба на землю выходил половиной солнечного, а на деле — пятая часть).
const SKY_SHARE: f32 = 0.4;
/// Освещённость от солнца над атмосферой, лк.
const SUN_LUX: f32 = 110_000.0;

/// Готовое небо сцены.
#[derive(Clone, Debug, PartialEq)]
pub struct Sky {
    /// Направление на солнце (единичное).
    pub sun: Vec3,
    /// Свет солнца на поверхность, повёрнутую к нему (единицы движка, с выдержкой).
    pub sun_light: Vec3,
    /// Коэффициенты Перeза A…E для Y, x, y.
    pub perez: [[f32; 5]; 3],
    /// Цвет зенита: Y (кд/м²), x, y.
    pub zenith: [f32; 3],
    /// Множитель яркости неба в единицы движка (с выдержкой).
    pub scale: f32,
    /// Свет неба и земли на поверхность с нормалью n (единицы движка): 9 гармоник на
    /// цвет, уже свёрнутые с косинусом и делённые на π.
    pub sh: [[f32; 3]; 9],
    /// Яркость земли под горизонтом (единицы движка).
    pub ground: Vec3,
    pub exposure: f32,
}

fn perez_coefficients(t: f32) -> [[f32; 5]; 3] {
    [
        [
            0.1787 * t - 1.4630,
            -0.3554 * t + 0.4275,
            -0.0227 * t + 5.3251,
            0.1206 * t - 2.5771,
            -0.0670 * t + 0.3703,
        ],
        [
            -0.0193 * t - 0.2592,
            -0.0665 * t + 0.0008,
            -0.0004 * t + 0.2125,
            -0.0641 * t - 0.8989,
            -0.0033 * t + 0.0452,
        ],
        [
            -0.0167 * t - 0.2608,
            -0.0950 * t + 0.0092,
            -0.0079 * t + 0.2102,
            -0.0441 * t - 1.6537,
            -0.0109 * t + 0.0529,
        ],
    ]
}

/// Функция распределения Перeза: `cos_theta` — косинус угла от зенита (не меньше 0,01),
/// `gamma` — угол до солнца. Как `sky_perez`.
pub fn perez(c: [f32; 5], cos_theta: f32, gamma: f32) -> f32 {
    let cg = gamma.cos();
    (1.0 + c[0] * (c[1] / cos_theta.max(0.01)).exp())
        * (1.0 + c[2] * (c[3] * gamma).exp() + c[4] * cg * cg)
}

/// xyY → линейный sRGB. Как `sky_xyy_rgb`.
pub fn xyy_to_rgb(x: f32, y: f32, big_y: f32) -> Vec3 {
    let y = y.max(1e-4);
    let (xx, zz) = (x / y * big_y, (1.0 - x - y) / y * big_y);
    Vec3::new(
        3.2406 * xx - 1.5372 * big_y - 0.4986 * zz,
        -0.9689 * xx + 1.8758 * big_y + 0.0415 * zz,
        0.0557 * xx - 0.2040 * big_y + 1.0570 * zz,
    )
    .max(Vec3::ZERO)
}

/// Пропускание воздуха для луча под высотой `h` (радианы) над горизонтом: рэлеевское и
/// аэрозольное рассеяние по воздушной массе (Kasten — Young). У горизонта синее
/// уходит первым — солнце желтеет и краснеет.
pub fn transmittance(h: f32, turbidity: f32) -> Vec3 {
    let deg = h.to_degrees().max(0.0);
    let mass = 1.0 / (h.max(0.0).sin() + 0.50572 * (deg + 6.07995).powf(-1.6364));
    let rayleigh = Vec3::new(0.0464, 0.108, 0.265);
    let mie = Vec3::splat(0.012 * turbidity);
    (-(rayleigh + mie) * mass).exp()
}

impl SkyEntry {
    pub fn check(&self) -> Result<(), String> {
        if !(-5.0..=90.0).contains(&self.sun_height) {
            return Err(format!(
                "небо: высота солнца {} — нужно от −5 до 90 градусов",
                self.sun_height
            ));
        }
        if !(1.7..=10.0).contains(&self.haze) {
            return Err(format!("небо: мутность {} — нужно от 1,7 до 10", self.haze));
        }
        if !(self.exposure > 0.0 && self.exposure <= 100.0) {
            return Err(format!("небо: выдержка {} — нужно больше 0", self.exposure));
        }
        Ok(())
    }

    /// Направление на солнце.
    pub fn sun(&self) -> Vec3 {
        let (h, a) = (self.sun_height.to_radians(), self.sun_turn.to_radians());
        Vec3::new(h.cos() * a.sin(), h.sin(), h.cos() * a.cos()).normalize()
    }

    /// Готовое небо: коэффициенты, свет солнца, гармоники света неба.
    pub fn resolve(&self) -> Sky {
        let sun = self.sun();
        // Формула Preetham не знает солнца ниже горизонта: небо считается как при солнце
        // на горизонте, а свет солнца гаснет.
        let h = self.sun_height.to_radians().max(0.0);
        let theta_s = (std::f32::consts::FRAC_PI_2 - h).min(1.55);
        let t = self.haze;
        let chi = (4.0 / 9.0 - t / 120.0) * (std::f32::consts::PI - 2.0 * theta_s);
        let yz = ((4.0453 * t - 4.9710) * chi.tan() - 0.2155 * t + 2.4192).max(0.05);
        let th = theta_s;
        let (th2, th3) = (th * th, th * th * th);
        let xz = t * t * (0.00166 * th3 - 0.00375 * th2 + 0.00209 * th)
            + t * (-0.02903 * th3 + 0.06377 * th2 - 0.03202 * th + 0.00394)
            + (0.11693 * th3 - 0.21196 * th2 + 0.06052 * th + 0.25886);
        let yzc = t * t * (0.00275 * th3 - 0.00610 * th2 + 0.00317 * th)
            + t * (-0.04214 * th3 + 0.08970 * th2 - 0.04153 * th + 0.00516)
            + (0.15346 * th3 - 0.26756 * th2 + 0.06670 * th + 0.26688);
        let below = (1.0 - (-self.sun_height / 5.0).clamp(0.0, 1.0)).max(0.0);
        let exposure = self.exposure;
        // Яркость неба: кд/м² из формулы (Yz дан в ккд/м²).
        let scale = 1000.0 * UNITS * SKY_SHARE * exposure * (0.3 + 0.7 * below);
        let sun_light = transmittance(h, t)
            * (SUN_LUX / std::f32::consts::PI * UNITS * exposure)
            * smooth_horizon(self.sun_height);
        let mut sky = Sky {
            sun,
            sun_light,
            perez: perez_coefficients(t),
            zenith: [yz, xz, yzc],
            scale,
            sh: [[0.0; 3]; 9],
            ground: Vec3::ZERO,
            exposure,
        };
        // Земля: рассеянно отражает солнце и небо (свет сверху на горизонтальную
        // поверхность), яркость = альбедо · освещённость / π — в единицах движка это
        // альбедо · свет.
        let up = sky.irradiance_numeric(Vec3::Y, Vec3::ZERO) + sun_light * sun.y.max(0.0);
        sky.ground = Vec3::from(self.ground) * up;
        sky.sh = sky.project_sh();
        sky
    }
}

/// Солнце у горизонта гаснет плавно (−2…+2 градуса: диск уходит за край).
fn smooth_horizon(height: f32) -> f32 {
    let x = ((height + 2.0) / 4.0).clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

impl Sky {
    /// Яркость неба в направлении `dir` (единицы движка), без солнечного диска; под
    /// горизонтом — земля. Как `sky_color`.
    pub fn radiance(&self, dir: Vec3) -> Vec3 {
        if dir.y < 0.0 {
            // Ниже горизонта: к земле, у самого горизонта — плавно к цвету горизонта.
            let horizon = self.sky_above(Vec3::new(dir.x, 0.0, dir.z).normalize_or(Vec3::X));
            let k = (-dir.y * 8.0).clamp(0.0, 1.0);
            return horizon.lerp(self.ground, k);
        }
        self.sky_above(dir)
    }

    fn sky_above(&self, dir: Vec3) -> Vec3 {
        let cos_theta = dir.y.max(0.0);
        let sun_up = Vec3::new(self.sun.x, self.sun.y.max(0.0), self.sun.z).normalize();
        let gamma = dir.dot(sun_up).clamp(-1.0, 1.0).acos();
        let theta_s = sun_up.y.clamp(-1.0, 1.0).acos().min(1.55);
        let f =
            |k: usize| perez(self.perez[k], cos_theta, gamma) / perez(self.perez[k], 1.0, theta_s);
        let big_y = self.zenith[0] * f(0);
        let x = self.zenith[1] * f(1);
        let y = self.zenith[2] * f(2);
        xyy_to_rgb(x, y, big_y) * self.scale
    }

    /// Свет неба и земли на поверхность с нормалью `n` перебором по сфере (эталон для
    /// гармоник; единицы движка: освещённость / π). `ground` — яркость под горизонтом
    /// (до того, как она посчитана, — нули).
    fn irradiance_numeric(&self, n: Vec3, ground: Vec3) -> Vec3 {
        let (rows, cols) = (48, 96);
        let mut sum = Vec3::ZERO;
        for i in 0..rows {
            let theta = (i as f32 + 0.5) / rows as f32 * std::f32::consts::PI;
            let (st, ct) = theta.sin_cos();
            for j in 0..cols {
                let phi = (j as f32 + 0.5) / cols as f32 * std::f32::consts::TAU;
                let d = Vec3::new(st * phi.cos(), ct, st * phi.sin());
                let c = d.dot(n);
                if c <= 0.0 {
                    continue;
                }
                let l = if d.y < 0.0 { ground } else { self.sky_above(d) };
                sum += l * c * st;
            }
        }
        let cell = std::f32::consts::PI / rows as f32 * std::f32::consts::TAU / cols as f32;
        sum * cell / std::f32::consts::PI
    }

    /// Гармоники света на поверхность: проекция яркости неба и земли, свёртка с
    /// косинусом (Ramamoorthi, Hanrahan 2001) и деление на π.
    fn project_sh(&self) -> [[f32; 3]; 9] {
        let (rows, cols) = (64, 128);
        let mut c = [Vec3::ZERO; 9];
        for i in 0..rows {
            let theta = (i as f32 + 0.5) / rows as f32 * std::f32::consts::PI;
            let (st, ct) = theta.sin_cos();
            for j in 0..cols {
                let phi = (j as f32 + 0.5) / cols as f32 * std::f32::consts::TAU;
                let d = Vec3::new(st * phi.cos(), ct, st * phi.sin());
                let l = self.radiance(d);
                let basis = sh_basis(d);
                for k in 0..9 {
                    c[k] += l * basis[k] * st;
                }
            }
        }
        let cell = std::f32::consts::PI / rows as f32 * std::f32::consts::TAU / cols as f32;
        let pi = std::f32::consts::PI;
        let band = [pi, 2.0 * pi / 3.0, pi / 4.0];
        let mut out = [[0.0; 3]; 9];
        for k in 0..9 {
            let b = band[if k == 0 {
                0
            } else if k < 4 {
                1
            } else {
                2
            }];
            out[k] = (c[k] * cell * b / pi).to_array();
        }
        out
    }

    /// Свет неба на поверхность с нормалью `n` по гармоникам. Как `sky_ambient`.
    pub fn ambient(&self, n: Vec3) -> Vec3 {
        let b = sh_basis(n);
        let s: Vec3 = self.sh.iter().zip(b).map(|(c, w)| Vec3::from(*c) * w).sum();
        s.max(Vec3::ZERO)
    }

    /// Запись для буфера сцены: направление на солнце (3), свет солнца (3), яркость
    /// земли (3), множитель неба (1), цвет зенита (3), коэффициенты Перeза (15),
    /// угол солнца от зенита (1), гармоники (27), выдержка (1), запас.
    pub fn words(&self) -> Vec<u32> {
        let mut w: Vec<f32> = Vec::with_capacity(SKY_WORDS);
        w.extend(self.sun.to_array());
        w.extend(self.sun_light.to_array());
        w.extend(self.ground.to_array());
        w.push(self.scale);
        w.extend(self.zenith);
        for p in &self.perez {
            w.extend(p);
        }
        let sun_up = Vec3::new(self.sun.x, self.sun.y.max(0.0), self.sun.z).normalize();
        w.push(sun_up.y.clamp(-1.0, 1.0).acos().min(1.55));
        for s in &self.sh {
            w.extend(s);
        }
        w.push(self.exposure);
        w.resize(SKY_WORDS, 0.0);
        w.into_iter().map(f32::to_bits).collect()
    }
}

/// Девять гармоник (до второй полосы) в направлении `d`. Как `sky_sh_basis`.
pub fn sh_basis(d: Vec3) -> [f32; 9] {
    [
        0.282_095,
        0.488_603 * d.y,
        0.488_603 * d.z,
        0.488_603 * d.x,
        1.092_548 * d.x * d.y,
        1.092_548 * d.y * d.z,
        0.315_392 * (3.0 * d.z * d.z - 1.0),
        1.092_548 * d.x * d.z,
        0.546_274 * (d.x * d.x - d.y * d.y),
    ]
}

/// Переход к белому для кадра с небом (ACES, приближение Narkowicz 2015): тени и
/// середина мягче, яркое плавно уходит в белый. Как `tonemap_aces`.
pub fn aces(x: Vec3) -> Vec3 {
    let a = x * (x * 2.51 + Vec3::splat(0.03));
    let b = x * (x * 2.43 + Vec3::splat(0.59)) + Vec3::splat(0.14);
    (a / b).clamp(Vec3::ZERO, Vec3::ONE)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(height: f32) -> SkyEntry {
        SkyEntry {
            sun_height: height,
            sun_turn: 30.0,
            haze: 2.8,
            exposure: 1.0,
            ground: default_ground(),
        }
    }

    #[test]
    fn солнце_там_где_сказано() {
        let s = SkyEntry {
            sun_turn: 90.0,
            ..entry(30.0)
        }
        .sun();
        assert!(
            (s.y - 0.5).abs() < 1e-5 && s.x > 0.86 && s.z.abs() < 1e-5,
            "{s}"
        );
    }

    #[test]
    fn небо_голубое_и_у_солнца_светлее() {
        let sky = entry(40.0).resolve();
        let zenith = sky.radiance(Vec3::Y);
        assert!(zenith.z > zenith.x, "зенит синий: {zenith}");
        let near_sun = sky.radiance((sky.sun + Vec3::Y * 0.05).normalize());
        let away = sky.radiance(Vec3::new(-sky.sun.x, 0.5, -sky.sun.z).normalize());
        assert!(near_sun.length() > away.length() * 2.0, "{near_sun} {away}");
    }

    #[test]
    fn низкое_солнце_теплее_и_слабее() {
        let noon = entry(60.0).resolve().sun_light;
        let evening = entry(6.0).resolve().sun_light;
        assert!(noon.x > 2.0 && noon.x < 3.5, "{noon}");
        assert!(evening.length() < noon.length() * 0.7);
        assert!(
            evening.x / evening.z > noon.x / noon.z * 1.3,
            "{noon} {evening}"
        );
        assert_eq!(entry(-5.0).resolve().sun_light, Vec3::ZERO);
    }

    #[test]
    fn гармоники_повторяют_перебор() {
        let sky = entry(30.0).resolve();
        for n in [
            Vec3::Y,
            -Vec3::Y,
            Vec3::X,
            Vec3::new(0.3, 0.5, -0.8).normalize(),
            sky.sun,
        ] {
            let want = sky.irradiance_numeric(n, sky.ground);
            let got = sky.ambient(n);
            let err = (got - want).length() / want.length().max(1e-3);
            assert!(err < 0.12, "{n}: {got} вместо {want}");
        }
        // Сверху неба больше, чем снизу от земли (земля светлая от солнца, поэтому разница
        // не в разы).
        let (up, down) = (sky.ambient(Vec3::Y), sky.ambient(-Vec3::Y));
        assert!(up.length() > down.length() * 1.2, "{up} {down}");
        // Сверху голубее, чем снизу.
        assert!(up.z / up.x > down.z / down.x, "{up} {down}");
    }

    #[test]
    fn запись_нужной_длины() {
        let w = entry(30.0).resolve().words();
        assert_eq!(w.len(), SKY_WORDS);
        assert_eq!(f32::from_bits(w[63]), 0.0);
        assert!((f32::from_bits(w[1]) - 0.5).abs() < 1e-5);
    }

    /// Снимок неба процессором для подбора вида: `SKY_PREVIEW=путь.png SKY_HEIGHT=20
    /// cargo test -p reyvec-sdf sky_preview -- --ignored`. Шар и пол под небом.
    #[test]
    #[ignore]
    fn sky_preview() {
        let Ok(path) = std::env::var("SKY_PREVIEW") else {
            return;
        };
        let height = std::env::var("SKY_HEIGHT").map_or(25.0, |v| v.parse().unwrap());
        let turn = std::env::var("SKY_TURN").map_or(200.0, |v| v.parse().unwrap());
        let sky = SkyEntry {
            sun_turn: turn,
            ..entry(height)
        }
        .resolve();
        let (w, h) = (960u32, 540u32);
        let eye = Vec3::new(0.0, 1.6, 4.0);
        let fwd = Vec3::new(0.0, 0.05, -1.0).normalize();
        let right = fwd.cross(Vec3::Y).normalize();
        let up = right.cross(fwd);
        let mut img = image::RgbImage::new(w, h);
        let ball = Vec3::new(0.0, 1.0, 0.0);
        for y in 0..h {
            for x in 0..w {
                let sx = (x as f32 + 0.5) / w as f32 * 2.0 - 1.0;
                let sy = 1.0 - (y as f32 + 0.5) / h as f32 * 2.0;
                let dir = (fwd * 1.2 + right * sx * 1.777 + up * sy).normalize();
                let oc = eye - ball;
                let b = oc.dot(dir);
                let disc = b * b - (oc.length_squared() - 1.0);
                let shade = |p: Vec3, n: Vec3, albedo: Vec3| {
                    let lit = if (p - ball).length() > 1.01 {
                        // пол: тень шара
                        let o = p - ball;
                        let bb = o.dot(sky.sun);
                        let dd = bb * bb - (o.length_squared() - 1.0);
                        !(dd > 0.0 && -bb - dd.sqrt() > 0.0)
                    } else {
                        true
                    };
                    albedo
                        * (sky.sun_light * n.dot(sky.sun).max(0.0) * if lit { 1.0 } else { 0.0 }
                            + sky.ambient(n))
                };
                let c = if disc > 0.0 && -b - disc.sqrt() > 0.0 {
                    let p = eye + dir * (-b - disc.sqrt());
                    shade(p, (p - ball).normalize(), Vec3::new(0.6, 0.25, 0.2))
                } else if dir.y < 0.0 {
                    let p = eye + dir * (-eye.y / dir.y);
                    let c = shade(p, Vec3::Y, Vec3::splat(0.2));
                    let d = (p - eye).length();
                    let haze = 1.0 - (-(d / 120.0).powi(2)).exp();
                    c.lerp(sky.radiance(dir), haze)
                } else {
                    let mut c = sky.radiance(dir);
                    if dir.dot(sky.sun) > 0.99996 {
                        c += sky.sun_light * 2000.0;
                    }
                    c
                };
                let c = aces(c);
                let srgb = c.to_array().map(|v| {
                    let v = if v <= 0.003_130_8 {
                        v * 12.92
                    } else {
                        1.055 * v.powf(1.0 / 2.4) - 0.055
                    };
                    (v.clamp(0.0, 1.0) * 255.0) as u8
                });
                img.put_pixel(x, y, image::Rgb(srgb));
            }
        }
        img.save(path).unwrap();
    }

    #[test]
    fn aces_не_выше_белого() {
        assert!(aces(Vec3::splat(100.0)).max_element() <= 1.0);
        assert!(aces(Vec3::ZERO).max_element() < 0.01);
        let mid = aces(Vec3::splat(0.18));
        assert!(mid.x > 0.15 && mid.x < 0.35, "{mid}");
    }
}
