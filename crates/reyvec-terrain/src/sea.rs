//! Спокойная вода и море (10.19, способ 7 плана): плоскость уровня с волнами по формуле —
//! сумма волн Герстнера (Tessendorf, «Simulating Ocean Water», 2001; GPU Gems 1, гл. 1).
//! Ничего не считается по шагам: высота воды в точке — формула от места и времени, поэтому
//! вода тянется до горизонта и не стоит памяти. Берег — где земля выше воды: луч глаза
//! видит то, что встретил раньше (`TerrainRays::hit_sea`).
//!
//! Волна Герстнера сдвигает точки воды не только вверх, но и по кругу: гребни острее,
//! впадины шире, как у настоящих волн. Чтобы узнать высоту над точкой (x, z), ищем, какая
//! точка спокойной воды туда сдвинулась (два шага «точка минус сдвиг»).
//!
//! Вдали мелкие волны тоньше пикселя мерцали бы; поэтому волна плавно гаснет, когда её
//! длина меньше 8 пикселей на этом расстоянии (`BLUR_PER_METER`). Та же формула — в шейдере
//! `include/terrain.slang`: этот файл — эталон.

use serde::Deserialize;

/// Волн в сумме.
pub const WAVES: usize = 8;
/// Слов на волну в разделе земли: направление x и z, волновое число, частота, высота,
/// острота, сдвиг фазы, длина.
pub const WAVE_WORDS: usize = 8;
/// Слов в разделе воды: 8 слов заголовка (уровень, материал, наибольшее отклонение от
/// уровня) и волны.
pub const SEA_WORDS: usize = 8 + WAVES * WAVE_WORDS;
/// Размытие волн вдали: метров на метр пути — около пикселя кадра 1080p при обзоре 60°.
pub const BLUR_PER_METER: f32 = 1.0e-3;
/// Шагов поиска воды вдоль луча (чаще у начала) и шагов уточнения пополам.
pub const SEA_MARCH: u32 = 24;
pub const SEA_REFINE: u32 = 10;
/// Шагов «точка минус сдвиг» при поиске высоты над точкой.
pub const SEA_INVERT: u32 = 2;

const G: f32 = 9.81;
const TAU: f32 = std::f32::consts::TAU;
/// Направления волн относительно ветра, градусы: разброс в обе стороны.
const SPREAD: [f32; WAVES] = [0.0, 23.0, -31.0, 47.0, -14.0, -58.0, 36.0, -42.0];
/// Острота: доля от предельной (1 — гребни сходятся в точку).
const STEEP: f32 = 0.6;

/// Вода в файле сцены: уровень, материал, откуда дует ветер и какие волны.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SeaDesc {
    /// Высота спокойной воды, м.
    pub level: f32,
    /// Материал воды (из материалов файла).
    pub material: String,
    /// Куда бегут волны, градусы от оси x к оси z.
    #[serde(default)]
    pub wind: f32,
    /// Высота волн от впадины до гребня, м (0 — гладкая вода, озеро — 0,1–0,3, море — 1–2).
    #[serde(default = "default_height")]
    pub height: f32,
    /// Длина самой длинной волны, м (остальные короче, до 1/18 этой).
    #[serde(default = "default_length")]
    pub length: f32,
}

fn default_height() -> f32 {
    0.3
}

fn default_length() -> f32 {
    12.0
}

/// Одна волна.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Wave {
    dir: [f32; 2],
    /// Волновое число 2π / длина.
    k: f32,
    /// Частота: на глубокой воде √(g·k).
    omega: f32,
    amp: f32,
    /// Острота Герстнера (Q): сдвиг по кругу — `steep · amp`.
    steep: f32,
    phase: f32,
    length: f32,
}

/// Вода с волнами: уровень и восемь волн, высота и нормаль в точке в момент времени.
#[derive(Clone, Debug, PartialEq)]
pub struct Sea {
    level: f32,
    waves: [Wave; WAVES],
}

impl Sea {
    /// Волны по описанию: длины от `length` вниз (каждая следующая в 1,5 раза короче),
    /// направления вокруг ветра, высоты пропорциональны длине, сумма высот — половина
    /// `height` (от уровня до гребня).
    pub fn new(desc: &SeaDesc) -> Result<Self, String> {
        let ok = |v: f32| v.is_finite();
        if !ok(desc.level) || !ok(desc.wind) || !ok(desc.height) || !ok(desc.length) {
            return Err("вода: числа должны быть конечными".into());
        }
        if desc.height < 0.0 || desc.length <= 0.0 {
            return Err("вода: высота волн не меньше 0, длина больше 0".into());
        }
        let lengths: [f32; WAVES] = std::array::from_fn(|i| desc.length / 1.5f32.powi(i as i32));
        let total: f32 = lengths.iter().sum();
        let waves = std::array::from_fn(|i| {
            let length = lengths[i];
            let a = (desc.wind + SPREAD[i]).to_radians();
            let k = TAU / length;
            let amp = 0.5 * desc.height * length / total;
            Wave {
                dir: [a.cos(), a.sin()],
                k,
                omega: (G * k).sqrt(),
                amp,
                // Сумма сдвигов по кругу не больше предельной: Q·k·a·N ≤ STEEP.
                steep: if amp > 0.0 {
                    STEEP / (k * amp * WAVES as f32)
                } else {
                    0.0
                },
                // Разные начала, чтобы гребни не сходились в одной точке.
                phase: i as f32 * 1.7,
                length,
            }
        });
        Ok(Sea {
            level: desc.level,
            waves,
        })
    }

    pub fn level(&self) -> f32 {
        self.level
    }

    /// Наибольшее отклонение воды от уровня, м.
    pub fn reach(&self) -> f32 {
        self.waves.iter().map(|w| w.amp).sum()
    }

    /// Слова раздела воды (как читает шейдер): уровень, материал, отклонение, волны.
    pub fn words(&self, material: u32) -> Vec<u32> {
        let mut out = vec![
            self.level.to_bits(),
            material,
            self.reach().to_bits(),
            0,
            0,
            0,
            0,
            0,
        ];
        for w in &self.waves {
            out.extend(
                [
                    w.dir[0], w.dir[1], w.k, w.omega, w.amp, w.steep, w.phase, w.length,
                ]
                .map(f32::to_bits),
            );
        }
        out
    }

    /// Раздел воды обратно из слов (лучи земли хранят только слова).
    pub(crate) fn from_words(words: &[u32]) -> Self {
        let f = |k: usize| f32::from_bits(words[k]);
        Sea {
            level: f(0),
            waves: std::array::from_fn(|i| {
                let b = 8 + i * WAVE_WORDS;
                Wave {
                    dir: [f(b), f(b + 1)],
                    k: f(b + 2),
                    omega: f(b + 3),
                    amp: f(b + 4),
                    steep: f(b + 5),
                    phase: f(b + 6),
                    length: f(b + 7),
                }
            }),
        }
    }

    /// Насколько видна волна при размытии `blur` м: 1 — длиной от 8 размытий, 0 — до 4.
    fn fade(w: &Wave, blur: f32) -> f32 {
        if blur <= 0.0 {
            return 1.0;
        }
        (w.length / (4.0 * blur) - 1.0).clamp(0.0, 1.0)
    }

    /// Точка спокойной воды, которую волны сдвинули в (x, z).
    fn source(&self, x: f32, z: f32, time: f32, blur: f32) -> [f32; 2] {
        let mut q = [x, z];
        for _ in 0..SEA_INVERT {
            let (mut dx, mut dz) = (0.0, 0.0);
            for w in &self.waves {
                let f = Self::fade(w, blur);
                let th = w.k * (w.dir[0] * q[0] + w.dir[1] * q[1]) - w.omega * time + w.phase;
                let c = f * w.steep * w.amp * th.cos();
                dx += c * w.dir[0];
                dz += c * w.dir[1];
            }
            q = [x - dx, z - dz];
        }
        q
    }

    /// Высота воды над (x, z) в момент `time`; `blur` — размытие (метров на пиксель там,
    /// откуда смотрят; 0 — все волны).
    pub fn height(&self, x: f32, z: f32, time: f32, blur: f32) -> f32 {
        let q = self.source(x, z, time, blur);
        let mut y = self.level;
        for w in &self.waves {
            let th = w.k * (w.dir[0] * q[0] + w.dir[1] * q[1]) - w.omega * time + w.phase;
            y += Self::fade(w, blur) * w.amp * th.sin();
        }
        y
    }

    /// Нормаль воды над (x, z) (формула Герстнера в сдвинутой точке).
    pub fn normal(&self, x: f32, z: f32, time: f32, blur: f32) -> [f32; 3] {
        let q = self.source(x, z, time, blur);
        let mut n = [0.0, 1.0, 0.0];
        for w in &self.waves {
            let f = Self::fade(w, blur);
            let th = w.k * (w.dir[0] * q[0] + w.dir[1] * q[1]) - w.omega * time + w.phase;
            let ka = f * w.k * w.amp;
            n[0] -= w.dir[0] * ka * th.cos();
            n[2] -= w.dir[1] * ka * th.cos();
            n[1] -= w.steep * ka * th.sin();
        }
        let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
        n.map(|c| c / l)
    }

    /// Луч до воды: расстояние вдоль `dir` (длины 1) не дальше `limit`, если луч сверху
    /// встречает воду. Глаз под водой воды не видит (`None`). Вода ищется в слое
    /// «уровень ± отклонение»: 24 шага, чаще у начала, до первой точки под водой, потом
    /// пополам 10 раз.
    pub fn ray(&self, from: [f32; 3], dir: [f32; 3], limit: f32, time: f32) -> Option<f32> {
        let reach = self.reach();
        let (top, bottom) = (self.level + reach, self.level - reach);
        let (t0, t1) = if dir[1].abs() < 1e-6 {
            if from[1] > top || from[1] < bottom {
                return None;
            }
            (0.0, limit)
        } else {
            let a = (top - from[1]) / dir[1];
            let b = (bottom - from[1]) / dir[1];
            (a.min(b).max(0.0), a.max(b).min(limit))
        };
        if t0 >= t1 {
            return None;
        }
        let above = |t: f32| {
            let p = [0, 1, 2].map(|k| from[k] + dir[k] * t);
            p[1] - self.height(p[0], p[2], time, BLUR_PER_METER * t)
        };
        if above(t0) < 0.0 {
            return None;
        }
        let mut lo = t0;
        let mut hi = None;
        for i in 1..=SEA_MARCH {
            let f = i as f32 / SEA_MARCH as f32;
            let t = t0 + (t1 - t0) * f * f;
            if above(t) < 0.0 {
                hi = Some(t);
                break;
            }
            lo = t;
        }
        let mut hi = hi?;
        for _ in 0..SEA_REFINE {
            let mid = 0.5 * (lo + hi);
            if above(mid) < 0.0 {
                hi = mid;
            } else {
                lo = mid;
            }
        }
        Some(0.5 * (lo + hi))
    }
}

/// Текущая вода в файле сцены (поле `flow` в `terrain`).
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FlowDesc {
    /// Материал воды (из материалов файла).
    pub material: String,
    /// Клетка воды, м: шаг карты высот, умноженный на 1, 2, 4… (1 м по умолчанию).
    #[serde(default = "one")]
    pub cell: f32,
    /// Родники: где (x, z) и сколько м³/с.
    #[serde(default)]
    pub springs: Vec<SpringDesc>,
    /// Налить до уровня в прямоугольнике при загрузке (пруд, запруда).
    #[serde(default)]
    pub fill: Vec<FillDesc>,
}

fn one() -> f32 {
    1.0
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SpringDesc {
    pub at: [f32; 2],
    pub rate: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FillDesc {
    pub from: [f32; 2],
    pub to: [f32; 2],
    pub level: f32,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sea(height: f32) -> Sea {
        Sea::new(&SeaDesc {
            level: 1.0,
            material: "вода".into(),
            wind: 30.0,
            height,
            length: 12.0,
        })
        .unwrap()
    }

    #[test]
    fn waves_stay_in_their_band_and_move() {
        let s = sea(0.8);
        assert!((s.reach() - 0.4).abs() < 1e-5);
        let (mut lo, mut hi) = (f32::MAX, f32::MIN);
        for i in 0..400 {
            let (x, z) = (i as f32 * 0.37, (i * 7 % 50) as f32 * 0.91);
            let y = s.height(x, z, 3.0, 0.0);
            lo = lo.min(y);
            hi = hi.max(y);
        }
        assert!(
            lo >= 1.0 - 0.4 - 1e-4 && hi <= 1.0 + 0.4 + 1e-4,
            "{lo} {hi}"
        );
        assert!(hi - lo > 0.3, "волны есть: {lo} {hi}");
        assert_ne!(s.height(2.0, 3.0, 0.0, 0.0), s.height(2.0, 3.0, 0.5, 0.0));
        // Гладкая вода — ровно уровень.
        let flat = sea(0.0);
        assert_eq!(flat.height(5.0, 7.0, 2.0, 0.0), 1.0);
        assert_eq!(flat.normal(5.0, 7.0, 2.0, 0.0), [0.0, 1.0, 0.0]);
        // Слова туда и обратно — та же вода.
        assert_eq!(Sea::from_words(&s.words(3)), s);
        assert_eq!(s.words(3).len(), SEA_WORDS);
    }

    #[test]
    fn far_waves_fade_and_normal_matches_the_slope() {
        let s = sea(0.6);
        // Вдали (размытие 1 м) короткие волны гаснут: сумма ближе к уровню.
        let spread = |blur: f32| {
            (0..200)
                .map(|i| (s.height(i as f32 * 0.53, i as f32 * 0.29, 1.0, blur) - 1.0).abs())
                .fold(0.0f32, f32::max)
        };
        assert!(spread(2.0) < spread(0.0));
        assert_eq!(spread(10.0), 0.0, "все волны короче 40 м погасли");
        // Нормаль — наклон высоты (разностью).
        for (x, z) in [(1.0, 2.0), (5.3, -4.1), (-7.7, 9.9)] {
            let e = 1e-3;
            let dx = (s.height(x + e, z, 1.3, 0.0) - s.height(x - e, z, 1.3, 0.0)) / (2.0 * e);
            let dz = (s.height(x, z + e, 1.3, 0.0) - s.height(x, z - e, 1.3, 0.0)) / (2.0 * e);
            let l = (dx * dx + 1.0 + dz * dz).sqrt();
            let want = [-dx / l, 1.0 / l, -dz / l];
            let n = s.normal(x, z, 1.3, 0.0);
            let dot: f32 = (0..3).map(|k| n[k] * want[k]).sum();
            assert!(dot > 0.995, "({x}, {z}): {n:?} против {want:?}");
        }
    }

    #[test]
    fn rays_find_the_water_surface() {
        let s = sea(0.6);
        let mut hits = 0;
        for i in 0..200 {
            let a = i as f32 * 0.071;
            let down = 0.08 + (i % 13) as f32 * 0.06;
            let l = (1.0 + down * down).sqrt();
            let dir = [a.cos() / l, -down / l, a.sin() / l];
            let from = [i as f32 * 0.3, 6.0, -(i as f32) * 0.2];
            let t = s
                .ray(from, dir, 500.0, 2.0)
                .expect("луч вниз встречает воду");
            hits += 1;
            let p = [0, 1, 2].map(|k| from[k] + dir[k] * t);
            let h = s.height(p[0], p[2], 2.0, BLUR_PER_METER * t);
            assert!((p[1] - h).abs() < 2e-3, "луч {i}: {} против {h}", p[1]);
            // Перебор мелкими шагами: раньше луч воды не встречал (кроме гребня у самого
            // попадания — шаг поиска 1/24 слоя).
            let mut u = 0.0;
            while u < t - 0.3 {
                let q = [0, 1, 2].map(|k| from[k] + dir[k] * u);
                assert!(q[1] >= s.height(q[0], q[2], 2.0, BLUR_PER_METER * u) - 0.02);
                u += 0.05;
            }
        }
        assert_eq!(hits, 200);
        // Вверх и из-под воды — мимо.
        assert_eq!(s.ray([0.0, 6.0, 0.0], [0.0, 1.0, 0.0], 100.0, 0.0), None);
        assert_eq!(s.ray([0.0, -3.0, 0.0], [0.6, 0.8, 0.0], 100.0, 0.0), None);
        // Дальше предела — мимо.
        assert_eq!(s.ray([0.0, 6.0, 0.0], [0.0, -1.0, 0.0], 4.0, 0.0), None);
    }
}
