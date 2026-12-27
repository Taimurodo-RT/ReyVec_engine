//! Плавности движка: как значение идёт от начала к концу за время перехода.
//!
//! Один набор на весь движок — все 30 кривых с easings.net, ровная (`linear`) и мягкая
//! «S» (`smooth`). Интерфейс (`.transition`, `.enter`, `.animation` в `.rui`), скрипты
//! Luau (`ease("out_back", t)`), сюжетные постановки, камера и эффекты берут кривую
//! отсюда по одному и тому же имени, а редактор рисует её картинку по [`Ease::points`].
//!
//! Имена: `out_cubic`, `in_out_back`… Принимаются и написания с сайта
//! (`easeOutCubic`, `ease-out-cubic`): регистр, `ease`, `_` и `-` не важны.
//!
//! Повтор игры: кривая — чистая функция без состояния. Одно и то же `t` на той же машине
//! всегда даёт один и тот же ответ до бита; f32 и f64 считаются отдельно, без переводов
//! туда-обратно, чтобы ответ не зависел от того, кто спросил.

/// Кривая плавности. Порядок — как на easings.net: семейство, в нём «разгон», «торможение»,
/// «разгон и торможение».
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Ease {
    /// Ровно, без разгона.
    Linear,
    /// Мягкое начало и конец (smoothstep): 3t² − 2t³.
    Smooth,
    InSine,
    OutSine,
    InOutSine,
    InQuad,
    OutQuad,
    InOutQuad,
    InCubic,
    /// Быстро в начале, мягко в конце. Так интерфейс двигался всегда — она и по умолчанию.
    #[default]
    OutCubic,
    InOutCubic,
    InQuart,
    OutQuart,
    InOutQuart,
    InQuint,
    OutQuint,
    InOutQuint,
    InExpo,
    OutExpo,
    InOutExpo,
    InCirc,
    OutCirc,
    InOutCirc,
    InBack,
    OutBack,
    InOutBack,
    InElastic,
    OutElastic,
    InOutElastic,
    InBounce,
    OutBounce,
    InOutBounce,
}

/// Семейство кривых: одна форма, три направления.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Family {
    /// Имя в коде: `sine`, `back`…
    pub name: &'static str,
    /// Русское название.
    pub title: &'static str,
    /// Чем отличается, простыми словами.
    pub about: &'static str,
}

/// Семейства по порядку easings.net (без `linear` и `smooth` — у них нет направлений).
pub const FAMILIES: &[Family] = &[
    Family {
        name: "sine",
        title: "Синус",
        about: "самая мягкая: едва заметный разгон",
    },
    Family {
        name: "quad",
        title: "Квадрат",
        about: "мягкая, чуть сильнее синуса",
    },
    Family {
        name: "cubic",
        title: "Куб",
        about: "заметная: так по умолчанию движется интерфейс",
    },
    Family {
        name: "quart",
        title: "Четвёртая степень",
        about: "резкая: долго стоит, потом быстро",
    },
    Family {
        name: "quint",
        title: "Пятая степень",
        about: "ещё резче четвёртой",
    },
    Family {
        name: "expo",
        title: "Экспонента",
        about: "самая резкая из гладких: почти рывок",
    },
    Family {
        name: "circ",
        title: "Круг",
        about: "по дуге круга: очень быстро у края",
    },
    Family {
        name: "back",
        title: "С замахом",
        about: "чуть отходит назад или проскакивает дальше конца",
    },
    Family {
        name: "elastic",
        title: "Пружина",
        about: "качается вокруг конца, как на резинке",
    },
    Family {
        name: "bounce",
        title: "Мячик",
        about: "отскакивает, как упавший мяч",
    },
];

/// Направление внутри семейства.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    /// Разгон: медленно в начале.
    In,
    /// Торможение: медленно в конце.
    Out,
    /// Разгон и торможение.
    InOut,
}

impl Ease {
    /// Все кривые: сначала `linear` и `smooth`, потом семейства по порядку easings.net.
    pub const ALL: [Ease; 32] = [
        Ease::Linear,
        Ease::Smooth,
        Ease::InSine,
        Ease::OutSine,
        Ease::InOutSine,
        Ease::InQuad,
        Ease::OutQuad,
        Ease::InOutQuad,
        Ease::InCubic,
        Ease::OutCubic,
        Ease::InOutCubic,
        Ease::InQuart,
        Ease::OutQuart,
        Ease::InOutQuart,
        Ease::InQuint,
        Ease::OutQuint,
        Ease::InOutQuint,
        Ease::InExpo,
        Ease::OutExpo,
        Ease::InOutExpo,
        Ease::InCirc,
        Ease::OutCirc,
        Ease::InOutCirc,
        Ease::InBack,
        Ease::OutBack,
        Ease::InOutBack,
        Ease::InElastic,
        Ease::OutElastic,
        Ease::InOutElastic,
        Ease::InBounce,
        Ease::OutBounce,
        Ease::InOutBounce,
    ];

    /// Имя в файлах и скриптах: `out_cubic`.
    pub fn name(self) -> &'static str {
        NAMES[self.index()]
    }

    fn index(self) -> usize {
        Self::ALL.iter().position(|e| *e == self).unwrap_or(0)
    }

    /// Семейство и направление; у `linear` и `smooth` — `None`.
    pub fn family(self) -> Option<(&'static Family, Direction)> {
        let i = self.index().checked_sub(2)?;
        let dir = match i % 3 {
            0 => Direction::In,
            1 => Direction::Out,
            _ => Direction::InOut,
        };
        Some((&FAMILIES[i / 3], dir))
    }

    /// Русское название: «Куб: торможение».
    pub fn title(self) -> String {
        match self.family() {
            None if self == Ease::Linear => "Ровно".to_owned(),
            None => "Мягкая S".to_owned(),
            Some((f, d)) => format!(
                "{}: {}",
                f.title,
                match d {
                    Direction::In => "разгон",
                    Direction::Out => "торможение",
                    Direction::InOut => "разгон и торможение",
                }
            ),
        }
    }

    /// Подсказка: чем кривая отличается.
    pub fn about(self) -> &'static str {
        match self.family() {
            None if self == Ease::Linear => "одна скорость от начала до конца",
            None => "мягко трогается и мягко встаёт, без перегибов",
            Some((f, _)) => f.about,
        }
    }

    /// Выходит ли кривая за 0…1 (замах, пружина): таким значениям нужен запас,
    /// например прозрачность их не выдержит, а сдвиг и размер — да.
    pub fn overshoots(self) -> bool {
        matches!(
            self.family(),
            Some((
                Family {
                    name: "back" | "elastic",
                    ..
                },
                _
            ))
        )
    }

    /// Кривая по имени: `out_back`, `easeOutBack`, `ease-out-back`, `OutBack`.
    pub fn parse(name: &str) -> Option<Ease> {
        let key = squash(name);
        Self::ALL.into_iter().find(|e| squash(e.name()) == key)
    }

    /// Доля пути на доле времени `t` (0…1; вне — прижимается к краям).
    pub fn at(self, t: f32) -> f32 {
        eval_f32(self, t.clamp(0.0, 1.0))
    }

    /// То же в f64 — для скриптов Luau, у которых числа f64.
    pub fn at_f64(self, t: f64) -> f64 {
        eval_f64(self, t.clamp(0.0, 1.0))
    }

    /// Значение между `a` и `b` на доле времени `t`.
    pub fn mix(self, a: f32, b: f32, t: f32) -> f32 {
        a + (b - a) * self.at(t)
    }

    /// `n` точек кривой (`n ≥ 2`): `[время, доля пути]` — по ним редактор рисует картинку.
    pub fn points(self, n: usize) -> Vec<[f32; 2]> {
        let n = n.max(2);
        (0..n)
            .map(|i| {
                let t = i as f32 / (n - 1) as f32;
                [t, self.at(t)]
            })
            .collect()
    }
}

const NAMES: [&str; 32] = [
    "linear",
    "smooth",
    "in_sine",
    "out_sine",
    "in_out_sine",
    "in_quad",
    "out_quad",
    "in_out_quad",
    "in_cubic",
    "out_cubic",
    "in_out_cubic",
    "in_quart",
    "out_quart",
    "in_out_quart",
    "in_quint",
    "out_quint",
    "in_out_quint",
    "in_expo",
    "out_expo",
    "in_out_expo",
    "in_circ",
    "out_circ",
    "in_out_circ",
    "in_back",
    "out_back",
    "in_out_back",
    "in_elastic",
    "out_elastic",
    "in_out_elastic",
    "in_bounce",
    "out_bounce",
    "in_out_bounce",
];

/// Имена всех кривых по порядку [`Ease::ALL`] — для сообщений об ошибке и подсказок.
pub fn names() -> &'static [&'static str] {
    &NAMES
}

fn squash(s: &str) -> String {
    let s: String = s
        .chars()
        .filter(|c| *c != '_' && *c != '-' && !c.is_whitespace())
        .flat_map(char::to_lowercase)
        .collect();
    s.strip_prefix("ease").unwrap_or(&s).to_owned()
}

// Формулы — как на easings.net, строка в строку. Одна и та же запись для f32 и f64.
macro_rules! eval {
    ($fn:ident, $bounce:ident, $f:ty, $pi:expr) => {
        fn $bounce(x: $f) -> $f {
            let n1: $f = 7.5625;
            let d1: $f = 2.75;
            if x < 1.0 / d1 {
                n1 * x * x
            } else if x < 2.0 / d1 {
                let x = x - 1.5 / d1;
                n1 * x * x + 0.75
            } else if x < 2.5 / d1 {
                let x = x - 2.25 / d1;
                n1 * x * x + 0.9375
            } else {
                let x = x - 2.625 / d1;
                n1 * x * x + 0.984375
            }
        }

        fn $fn(e: Ease, x: $f) -> $f {
            let pi: $f = $pi;
            let two: $f = 2.0;
            let c1: $f = 1.70158;
            let c2: $f = c1 * 1.525;
            let c3: $f = c1 + 1.0;
            let c4: $f = (2.0 * pi) / 3.0;
            let c5: $f = (2.0 * pi) / 4.5;
            match e {
                Ease::Linear => x,
                Ease::Smooth => x * x * (3.0 - 2.0 * x),
                Ease::InSine => 1.0 - ((x * pi) / 2.0).cos(),
                Ease::OutSine => ((x * pi) / 2.0).sin(),
                Ease::InOutSine => -((pi * x).cos() - 1.0) / 2.0,
                Ease::InQuad => x * x,
                Ease::OutQuad => 1.0 - (1.0 - x) * (1.0 - x),
                Ease::InOutQuad => {
                    if x < 0.5 {
                        2.0 * x * x
                    } else {
                        1.0 - (-2.0 * x + 2.0).powi(2) / 2.0
                    }
                }
                Ease::InCubic => x * x * x,
                Ease::OutCubic => 1.0 - (1.0 - x).powi(3),
                Ease::InOutCubic => {
                    if x < 0.5 {
                        4.0 * x * x * x
                    } else {
                        1.0 - (-2.0 * x + 2.0).powi(3) / 2.0
                    }
                }
                Ease::InQuart => x.powi(4),
                Ease::OutQuart => 1.0 - (1.0 - x).powi(4),
                Ease::InOutQuart => {
                    if x < 0.5 {
                        8.0 * x.powi(4)
                    } else {
                        1.0 - (-2.0 * x + 2.0).powi(4) / 2.0
                    }
                }
                Ease::InQuint => x.powi(5),
                Ease::OutQuint => 1.0 - (1.0 - x).powi(5),
                Ease::InOutQuint => {
                    if x < 0.5 {
                        16.0 * x.powi(5)
                    } else {
                        1.0 - (-2.0 * x + 2.0).powi(5) / 2.0
                    }
                }
                Ease::InExpo => {
                    if x == 0.0 {
                        0.0
                    } else {
                        two.powf(10.0 * x - 10.0)
                    }
                }
                Ease::OutExpo => {
                    if x == 1.0 {
                        1.0
                    } else {
                        1.0 - two.powf(-10.0 * x)
                    }
                }
                Ease::InOutExpo => {
                    if x == 0.0 {
                        0.0
                    } else if x == 1.0 {
                        1.0
                    } else if x < 0.5 {
                        two.powf(20.0 * x - 10.0) / 2.0
                    } else {
                        (2.0 - two.powf(-20.0 * x + 10.0)) / 2.0
                    }
                }
                Ease::InCirc => 1.0 - (1.0 - x * x).max(0.0).sqrt(),
                Ease::OutCirc => (1.0 - (x - 1.0).powi(2)).max(0.0).sqrt(),
                Ease::InOutCirc => {
                    if x < 0.5 {
                        (1.0 - (1.0 - (2.0 * x).powi(2)).max(0.0).sqrt()) / 2.0
                    } else {
                        ((1.0 - (-2.0 * x + 2.0).powi(2)).max(0.0).sqrt() + 1.0) / 2.0
                    }
                }
                Ease::InBack => c3 * x * x * x - c1 * x * x,
                Ease::OutBack => 1.0 + c3 * (x - 1.0).powi(3) + c1 * (x - 1.0).powi(2),
                Ease::InOutBack => {
                    if x < 0.5 {
                        ((2.0 * x).powi(2) * ((c2 + 1.0) * 2.0 * x - c2)) / 2.0
                    } else {
                        ((2.0 * x - 2.0).powi(2) * ((c2 + 1.0) * (x * 2.0 - 2.0) + c2) + 2.0) / 2.0
                    }
                }
                Ease::InElastic => {
                    if x == 0.0 {
                        0.0
                    } else if x == 1.0 {
                        1.0
                    } else {
                        -two.powf(10.0 * x - 10.0) * ((x * 10.0 - 10.75) * c4).sin()
                    }
                }
                Ease::OutElastic => {
                    if x == 0.0 {
                        0.0
                    } else if x == 1.0 {
                        1.0
                    } else {
                        two.powf(-10.0 * x) * ((x * 10.0 - 0.75) * c4).sin() + 1.0
                    }
                }
                Ease::InOutElastic => {
                    if x == 0.0 {
                        0.0
                    } else if x == 1.0 {
                        1.0
                    } else if x < 0.5 {
                        -(two.powf(20.0 * x - 10.0) * ((20.0 * x - 11.125) * c5).sin()) / 2.0
                    } else {
                        (two.powf(-20.0 * x + 10.0) * ((20.0 * x - 11.125) * c5).sin()) / 2.0 + 1.0
                    }
                }
                Ease::InBounce => 1.0 - $bounce(1.0 - x),
                Ease::OutBounce => $bounce(x),
                Ease::InOutBounce => {
                    if x < 0.5 {
                        (1.0 - $bounce(1.0 - 2.0 * x)) / 2.0
                    } else {
                        (1.0 + $bounce(2.0 * x - 1.0)) / 2.0
                    }
                }
            }
        }
    };
}

eval!(eval_f32, bounce_f32, f32, std::f32::consts::PI);
eval!(eval_f64, bounce_f64, f64, std::f64::consts::PI);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_list_agree() {
        for (i, e) in Ease::ALL.iter().enumerate() {
            assert_eq!(e.index(), i);
            assert_eq!(Ease::parse(e.name()), Some(*e), "{}", e.name());
            assert!(!e.title().is_empty() && !e.about().is_empty());
        }
        assert_eq!(FAMILIES.len() * 3 + 2, Ease::ALL.len());
        assert_eq!(Ease::default(), Ease::OutCubic);
    }

    #[test]
    fn site_spellings_parse() {
        assert_eq!(Ease::parse("easeInOutCubic"), Some(Ease::InOutCubic));
        assert_eq!(Ease::parse("ease-out-back"), Some(Ease::OutBack));
        assert_eq!(Ease::parse("OutBounce"), Some(Ease::OutBounce));
        assert_eq!(Ease::parse("linear"), Some(Ease::Linear));
        assert_eq!(Ease::parse("bouncy"), None);
        assert_eq!(Ease::OutCubic.title(), "Куб: торможение");
    }

    /// Все кривые начинаются в 0 и кончаются в 1; без замаха не выходят за 0…1.
    #[test]
    fn ends_and_range() {
        for e in Ease::ALL {
            assert!(e.at(0.0).abs() < 1e-6, "{} в 0: {}", e.name(), e.at(0.0));
            assert!(
                (e.at(1.0) - 1.0).abs() < 1e-6,
                "{} в 1: {}",
                e.name(),
                e.at(1.0)
            );
            assert!(e.at_f64(0.0).abs() < 1e-12 && (e.at_f64(1.0) - 1.0).abs() < 1e-12);
            for [t, v] in e.points(201) {
                assert!(v.is_finite(), "{} в {t}", e.name());
                if !e.overshoots() {
                    assert!((-1e-6..=1.0 + 1e-6).contains(&v), "{} в {t}: {v}", e.name());
                }
            }
        }
    }

    /// Значения с easings.net (их же формулы в JS, посчитано на сайте).
    #[test]
    fn known_values() {
        let near = |a: f64, b: f64| (a - b).abs() < 1e-9;
        assert!(near(Ease::InOutCubic.at_f64(0.25), 0.0625));
        assert!(near(Ease::OutQuad.at_f64(0.5), 0.75));
        assert!(near(
            Ease::InSine.at_f64(0.5),
            1.0 - (std::f64::consts::FRAC_PI_4).cos()
        ));
        assert!(near(Ease::OutBounce.at_f64(0.5), 0.765625));
        assert!(near(Ease::InExpo.at_f64(0.5), 2f64.powf(-5.0)));
        // Замах: в начале уходит ниже нуля, в конце проскакивает выше единицы.
        assert!(Ease::InBack.at_f64(0.2) < 0.0);
        assert!(Ease::OutBack.at_f64(0.8) > 1.0);
        assert!(Ease::OutElastic.at_f64(0.1) > 1.0);
    }

    /// Старые плавности движка — те же числа до бита: интерфейс (`1 − (1 − x)³`) и
    /// сюжетные постановки (smoothstep).
    #[test]
    fn old_engine_curves_are_bit_exact() {
        for i in 0..=1000 {
            let x = i as f32 / 1000.0;
            assert_eq!(
                Ease::OutCubic.at(x).to_bits(),
                (1.0 - (1.0 - x).powi(3)).to_bits()
            );
            assert_eq!(
                Ease::Smooth.at(x).to_bits(),
                (x * x * (3.0 - 2.0 * x)).to_bits()
            );
        }
    }

    /// Вне 0…1 время прижимается к краям, кривая не улетает.
    #[test]
    fn clamps_time() {
        assert_eq!(Ease::OutBack.at(-3.0), 0.0);
        assert_eq!(Ease::OutBack.at(7.0), 1.0);
        assert_eq!(Ease::InOutQuad.mix(10.0, 20.0, 0.5), 15.0);
    }
}
