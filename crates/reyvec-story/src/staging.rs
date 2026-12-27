//! Постановка кадра визуальной новеллы (Нв.4): как кадр сменяется во времени.
//!
//! Карточка «Сцена» задаёт кадр целиком ([`Shot`]), а [`Staging`] решает, что видно в
//! каждый миг перехода: затемнение (`fade`), растворение старого фона в новом
//! (`dissolve`), вход и уход персонажей (проявляются и въезжают со своей стороны),
//! тряска, вспышка и приближение. Считает процессор, экран `.rui` только берёт числа
//! (ключи `story.scene.dark`, `…alpha`, `…x` и другие у [`crate::bridge::Stage`]).

use crate::format::{Actor, Shot, Spot};

/// Сколько секунд персонаж входит или уходит.
pub const ENTER: f32 = 0.3;
/// На сколько пикселей экрана 1920×1080 въезжает входящий.
pub const SLIDE: f32 = 48.0;
/// Сколько секунд кадр плавно приближается или отдаляется.
pub const ZOOM_TIME: f32 = 0.6;
/// Размах тряски в начале, пикселей.
pub const SHAKE: f32 = 18.0;

/// Где стоит середина места по умолчанию, доля ширины экрана: портрет шириной 34 %
/// прижат к левому краю, по центру или к правому.
pub fn spot_center(spot: Spot) -> f32 {
    match spot {
        Spot::Left => 0.17,
        Spot::Center => 0.5,
        Spot::Right => 0.83,
    }
}

/// Один персонаж на месте: кто, насколько виден и откуда въезжает.
#[derive(Clone, Debug, Default, PartialEq)]
struct Figure {
    actor: Option<Actor>,
    /// 0…1: виден ли.
    alpha: f32,
    /// Уходит: `alpha` идёт к нулю, потом место пустеет.
    leaving: bool,
}

/// Что видно в этот миг.
#[derive(Clone, Debug, PartialEq)]
pub struct Look {
    /// Кадр, чьи фон и музыка видны (во время затемнения — старый до середины).
    pub shot: Option<Shot>,
    /// Старый фон, который растворяется поверх нового, и насколько он ещё виден.
    pub old_background: String,
    pub old_alpha: f32,
    /// Затемнение 0…1 и белая вспышка 0…1 поверх всего кадра.
    pub dark: f32,
    pub flash: f32,
    /// Сдвиг тряски и приближение кадра.
    pub shake: [f32; 2],
    pub zoom: f32,
    /// Персонаж на каждом месте ([`Spot::ALL`]): кто, виден ли, сдвиг по ширине.
    pub figures: [(Option<Actor>, f32, f32); 3],
}

/// Переходы кадра новеллы во времени (Нв.4).
#[derive(Clone, Debug, PartialEq)]
pub struct Staging {
    /// Кадр, который сейчас на экране.
    shown: Option<Shot>,
    /// Кадр ждёт середины затемнения.
    next: Option<Option<Shot>>,
    /// Затемнение: всего секунд и сколько прошло.
    fade: (f32, f32),
    /// Растворение старого фона: какой, всего секунд, прошло.
    dissolve: (String, f32, f32),
    flash: (f32, f32),
    shake: (f32, f32),
    /// Приближение: откуда, куда и сколько прошло.
    zoom: (f32, f32, f32),
    figures: [Figure; 3],
}

fn zoom_of(shot: Option<&Shot>) -> f32 {
    shot.map_or(1.0, |s| if s.zoom > 0.0 { s.zoom } else { 1.0 })
}

/// Плавное начало и конец: 0…1 → 0…1 — мягкая S (`smooth`) из общего набора движка.
fn ease(t: f32) -> f32 {
    reyvec_ease::Ease::Smooth.at(t)
}

impl Default for Staging {
    fn default() -> Self {
        Staging {
            shown: None,
            next: None,
            fade: (0.0, 0.0),
            dissolve: (String::new(), 0.0, 0.0),
            flash: (0.0, 0.0),
            shake: (0.0, 0.0),
            zoom: (1.0, 1.0, ZOOM_TIME),
            figures: Default::default(),
        }
    }
}

impl Staging {
    pub fn new() -> Staging {
        Staging::default()
    }

    /// Пришёл новый кадр. С затемнением старый кадр темнеет и сменяется в его
    /// середине; без него фон растворяется (если `dissolve`), персонажи входят и уходят.
    pub fn set(&mut self, shot: Option<&Shot>) {
        let fade = shot.map_or(0.0, |s| s.fade.max(0.0));
        if fade > 0.0 && self.shown.is_some() {
            self.fade = (fade, 0.0);
            self.next = Some(shot.cloned());
        } else if fade > 0.0 {
            // Из ничего — проявляемся из темноты.
            self.fade = (fade, fade / 2.0);
            self.next = None;
            self.swap(shot, false);
        } else {
            self.fade = (0.0, 0.0);
            self.next = None;
            self.swap(shot, true);
        }
    }

    /// Кадр сменился на экране: `smooth` — персонажи входят и уходят, фон растворяется.
    fn swap(&mut self, shot: Option<&Shot>, smooth: bool) {
        let old = self.shown.take();
        let old_bg = old
            .as_ref()
            .map(|s| s.background.clone())
            .unwrap_or_default();
        let new_bg = shot.map(|s| s.background.clone()).unwrap_or_default();
        let dissolve = shot.map_or(0.0, |s| s.dissolve.max(0.0));
        self.dissolve = if smooth && dissolve > 0.0 && old_bg != new_bg && !old_bg.is_empty() {
            (old_bg, dissolve, 0.0)
        } else {
            (String::new(), 0.0, 0.0)
        };
        for (i, spot) in Spot::ALL.into_iter().enumerate() {
            let want = shot.and_then(|s| s.actor(spot)).cloned();
            let f = &mut self.figures[i];
            let same = |a: &Option<Actor>, b: &Option<Actor>| match (a, b) {
                (Some(a), Some(b)) => a.who == b.who,
                _ => false,
            };
            match want {
                Some(a) if same(&f.actor, &Some(a.clone())) && !f.leaving => {
                    // Тот же: новое настроение и место сразу.
                    f.actor = Some(a);
                }
                Some(a) => {
                    *f = Figure {
                        actor: Some(a),
                        alpha: if smooth { 0.0 } else { 1.0 },
                        leaving: false,
                    };
                }
                None if f.actor.is_some() && smooth => f.leaving = true,
                None => *f = Figure::default(),
            }
        }
        let (from, to) = (zoom_of(old.as_ref()), zoom_of(shot));
        let now = self.zoom_now();
        self.zoom = if smooth && from != to {
            (now, to, 0.0)
        } else {
            (to, to, ZOOM_TIME)
        };
        if let Some(s) = shot {
            self.flash = (s.flash.max(0.0), 0.0);
            self.shake = (s.shake.max(0.0), 0.0);
        }
        self.shown = shot.cloned();
    }

    fn zoom_now(&self) -> f32 {
        let (a, b, t) = self.zoom;
        a + (b - a) * ease(t / ZOOM_TIME)
    }

    /// Прошло `seconds`.
    pub fn tick(&mut self, seconds: f32) {
        let dt = seconds.max(0.0);
        if self.fade.0 > 0.0 {
            let half = self.fade.0 / 2.0;
            let was = self.fade.1;
            self.fade.1 += dt;
            if was < half
                && self.fade.1 >= half
                && let Some(next) = self.next.take()
            {
                self.swap(next.as_ref(), false);
            }
            if self.fade.1 >= self.fade.0 {
                self.fade = (0.0, 0.0);
            }
        }
        self.dissolve.2 += dt;
        if self.dissolve.2 >= self.dissolve.1 {
            self.dissolve = (String::new(), 0.0, 0.0);
        }
        self.flash.1 += dt;
        self.shake.1 += dt;
        self.zoom.2 = (self.zoom.2 + dt).min(ZOOM_TIME);
        let step = dt / ENTER;
        for f in &mut self.figures {
            if f.leaving {
                f.alpha -= step;
                if f.alpha <= 0.0 {
                    *f = Figure::default();
                }
            } else if f.actor.is_some() {
                f.alpha = (f.alpha + step).min(1.0);
            }
        }
    }

    /// Все переходы — сразу к концу («Пропуск», откат, загрузка).
    pub fn finish(&mut self) {
        if let Some(next) = self.next.take() {
            self.swap(next.as_ref(), false);
        }
        self.fade = (0.0, 0.0);
        self.dissolve = (String::new(), 0.0, 0.0);
        self.flash.1 = self.flash.0;
        self.shake.1 = self.shake.0;
        self.zoom.2 = ZOOM_TIME;
        for f in &mut self.figures {
            if f.leaving {
                *f = Figure::default();
            } else if f.actor.is_some() {
                f.alpha = 1.0;
            }
        }
    }

    /// Идёт затемнение: реплика ждёт его конца, не печатаясь.
    pub fn fading(&self) -> bool {
        self.fade.0 > 0.0
    }

    /// Что-то ещё движется.
    pub fn busy(&self) -> bool {
        self.fade.0 > 0.0
            || self.dissolve.1 > 0.0
            || self.flash.1 < self.flash.0
            || self.shake.1 < self.shake.0
            || self.zoom.2 < ZOOM_TIME
            || self
                .figures
                .iter()
                .any(|f| f.leaving || (f.actor.is_some() && f.alpha < 1.0))
    }

    pub fn look(&self) -> Look {
        let dark = if self.fade.0 > 0.0 {
            let half = self.fade.0 / 2.0;
            let t = self.fade.1;
            if t < half {
                ease(t / half)
            } else {
                1.0 - ease((t - half) / half)
            }
        } else {
            0.0
        };
        let old_alpha = if self.dissolve.1 > 0.0 {
            1.0 - ease(self.dissolve.2 / self.dissolve.1)
        } else {
            0.0
        };
        let flash = if self.flash.0 > 0.0 {
            (1.0 - self.flash.1 / self.flash.0).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let shake = if self.shake.0 > 0.0 && self.shake.1 < self.shake.0 {
            let k = SHAKE * (1.0 - self.shake.1 / self.shake.0);
            let t = self.shake.1;
            [k * (t * 53.0).sin(), k * 0.6 * (t * 41.0).cos()]
        } else {
            [0.0, 0.0]
        };
        let figures = std::array::from_fn(|i| {
            let spot = Spot::ALL[i];
            let f = &self.figures[i];
            let Some(a) = &f.actor else {
                return (None, 0.0, 0.0);
            };
            let alpha = ease(f.alpha);
            let home = a.at.map_or(0.0, |at| (at - spot_center(spot)) * 1920.0);
            // Входящий въезжает со своей стороны, уходящий туда же уезжает.
            let side = match spot {
                Spot::Left => -1.0,
                Spot::Center => 0.0,
                Spot::Right => 1.0,
            };
            let slide = if side == 0.0 {
                0.0
            } else {
                side * SLIDE * (1.0 - alpha)
            };
            (Some(a.clone()), alpha, home + slide)
        });
        Look {
            shot: self.shown.clone(),
            old_background: self.dissolve.0.clone(),
            old_alpha,
            dark,
            flash,
            shake,
            zoom: self.zoom_now(),
            figures,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn actor(who: &str) -> Option<Actor> {
        Some(Actor {
            who: who.into(),
            ..Actor::default()
        })
    }

    fn shot(bg: &str, left: Option<Actor>, right: Option<Actor>) -> Shot {
        Shot {
            background: bg.into(),
            left,
            right,
            ..Shot::default()
        }
    }

    #[test]
    fn a_figure_comes_in_from_its_side_and_leaves_the_same_way() {
        let mut s = Staging::new();
        s.set(Some(&shot("les", actor("asya"), None)));
        s.finish();
        assert_eq!(s.look().figures[0].1, 1.0);
        // Справа входит лесник: сначала не виден и сдвинут вправо.
        s.set(Some(&shot("les", actor("asya"), actor("lesnik"))));
        let (who, alpha, x) = s.look().figures[2].clone();
        assert_eq!(who.unwrap().who, "lesnik");
        assert_eq!(alpha, 0.0);
        assert_eq!(x, SLIDE);
        s.tick(ENTER / 2.0);
        let (_, alpha, x) = s.look().figures[2].clone();
        assert!(
            alpha > 0.3 && alpha < 0.7 && x > 0.0 && x < SLIDE,
            "{alpha} {x}"
        );
        assert_eq!(s.look().figures[0].1, 1.0, "Ася стоит как стояла");
        s.tick(ENTER);
        assert_eq!(s.look().figures[2].1, 1.0);
        assert!(!s.busy());
        // Ася уходит: ещё видна, потом место пустеет.
        s.set(Some(&shot("les", None, actor("lesnik"))));
        assert!(s.look().figures[0].0.is_some());
        s.tick(ENTER / 2.0);
        let (_, alpha, x) = s.look().figures[0].clone();
        assert!(alpha > 0.0 && alpha < 1.0 && x < 0.0, "{alpha} {x}");
        s.tick(ENTER);
        assert_eq!(s.look().figures[0], (None, 0.0, 0.0));
    }

    #[test]
    fn fade_darkens_swaps_in_the_middle_and_lightens() {
        let mut s = Staging::new();
        s.set(Some(&shot("les", actor("asya"), None)));
        s.finish();
        let mut night = shot("noch", None, actor("lesnik"));
        night.fade = 1.0;
        s.set(Some(&night));
        assert_eq!(s.look().dark, 0.0);
        assert_eq!(
            s.look().shot.unwrap().background,
            "les",
            "до середины — старый кадр"
        );
        s.tick(0.25);
        let l = s.look();
        assert!(l.dark > 0.3 && l.dark < 0.7, "{}", l.dark);
        s.tick(0.26);
        let l = s.look();
        assert_eq!(l.shot.unwrap().background, "noch", "после середины — новый");
        assert!(l.dark > 0.9, "{}", l.dark);
        assert_eq!(l.figures[2].1, 1.0, "в темноте персонажи встают сразу");
        assert!(l.figures[0].0.is_none());
        s.tick(0.5);
        assert_eq!(s.look().dark, 0.0);
        assert!(!s.busy());
    }

    #[test]
    fn dissolve_keeps_the_old_background_on_top_for_a_while() {
        let mut s = Staging::new();
        s.set(Some(&shot("les", None, None)));
        let mut next = shot("doroga", None, None);
        next.dissolve = 2.0;
        s.set(Some(&next));
        let l = s.look();
        assert_eq!(l.shot.unwrap().background, "doroga");
        assert_eq!((l.old_background.as_str(), l.old_alpha), ("les", 1.0));
        s.tick(1.0);
        assert!((s.look().old_alpha - 0.5).abs() < 0.01);
        s.tick(1.0);
        assert_eq!(s.look().old_alpha, 0.0);
        assert_eq!(s.look().old_background, "");
    }

    #[test]
    fn shake_flash_and_zoom_play_and_end() {
        let mut s = Staging::new();
        s.set(Some(&shot("les", None, None)));
        let mut boom = shot("les", None, None);
        boom.shake = 0.5;
        boom.flash = 0.4;
        boom.zoom = 1.3;
        s.set(Some(&boom));
        assert_eq!(s.look().flash, 1.0);
        assert_eq!(s.look().zoom, 1.0);
        s.tick(0.1);
        let l = s.look();
        assert!(l.shake[0].abs() + l.shake[1].abs() > 1.0, "{:?}", l.shake);
        assert!(l.flash > 0.5 && l.flash < 1.0);
        assert!(l.zoom > 1.0 && l.zoom < 1.3);
        s.tick(1.0);
        let l = s.look();
        assert_eq!((l.shake, l.flash, l.zoom), ([0.0, 0.0], 0.0, 1.3));
        assert!(!s.busy());
    }

    #[test]
    fn a_free_spot_moves_the_figure() {
        let mut s = Staging::new();
        let mut a = actor("asya");
        a.as_mut().unwrap().at = Some(0.35);
        s.set(Some(&shot("les", a, None)));
        s.finish();
        let x = s.look().figures[0].2;
        assert!((x - (0.35 - 0.17) * 1920.0).abs() < 0.5, "{x}");
    }

    #[test]
    fn finish_ends_everything_at_once() {
        let mut s = Staging::new();
        s.set(Some(&shot("les", actor("asya"), None)));
        let mut night = shot("noch", None, actor("lesnik"));
        night.fade = 2.0;
        night.shake = 1.0;
        s.set(Some(&night));
        s.finish();
        let l = s.look();
        assert_eq!(l.shot.unwrap().background, "noch");
        assert_eq!((l.dark, l.shake), (0.0, [0.0, 0.0]));
        assert!(l.figures[0].0.is_none());
        assert_eq!(l.figures[2].1, 1.0);
        assert!(!s.busy());
    }
}

#[cfg(test)]
mod text_tests {
    use crate::format::Shot;

    /// Нв.4: постановка пишется в строку текстового вида и читается обратно.
    #[test]
    fn staging_words_go_to_the_text_line_and_back() {
        let line = "фон=les.png слева=asya:rada@0.3 справа=lesnik затемнение=0.5 \
                    растворение=1 тряска=0.4 вспышка=0.3 приближение=1.2";
        let shot = Shot::parse_line(line).unwrap();
        assert_eq!(shot.left.as_ref().unwrap().at, Some(0.3));
        assert_eq!(shot.left.as_ref().unwrap().mood, "rada");
        assert_eq!(
            (shot.fade, shot.dissolve, shot.shake, shot.flash, shot.zoom),
            (0.5, 1.0, 0.4, 0.3, 1.2)
        );
        assert_eq!(Shot::parse_line(&shot.to_line()).unwrap(), shot);
        assert!(Shot::parse_line("слева=asya@где").is_err());
    }
}
