//! Полёт камерой в сцене «3D» (7.1). Клавиши описаны таблицей [`FLY_KEYS`], как
//! привязки управления (решение 0015): по ней строится и подсказка на панели.
//!
//! - W A S D — вперёд, влево, назад, вправо; E и Q — вверх и вниз; Shift — быстрее.
//! - Зажатая левая или правая кнопка мыши — смотреть вокруг.
//! - Колесо — скорость полёта. Tab — перспектива или плоская камера. R — камера в начало.
//! - C — поднести к лицу экран в мире и обратно, L — достать телефон в руке и убрать
//!   (`crate::close_up`).
//! - U — встать человечком и ходить (9.17, [`walk_wish`]): W A S D, Shift — бегом,
//!   пробел — прыжок, E — нажать кнопку в мире (9.17б); U ещё раз — снова полёт.

use reyvec_sdf::FlyInput;
use winit::keyboard::KeyCode;

/// Движение полёта.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FlyMove {
    Forward,
    Back,
    Left,
    Right,
    Up,
    Down,
    Fast,
}

/// Клавиши полёта (по месту на клавиатуре, раскладка не важна).
pub(crate) const FLY_KEYS: &[(FlyMove, &[KeyCode])] = &[
    (FlyMove::Forward, &[KeyCode::KeyW, KeyCode::ArrowUp]),
    (FlyMove::Back, &[KeyCode::KeyS, KeyCode::ArrowDown]),
    (FlyMove::Left, &[KeyCode::KeyA, KeyCode::ArrowLeft]),
    (FlyMove::Right, &[KeyCode::KeyD, KeyCode::ArrowRight]),
    (FlyMove::Up, &[KeyCode::KeyE, KeyCode::Space]),
    (FlyMove::Down, &[KeyCode::KeyQ, KeyCode::ControlLeft]),
    (FlyMove::Fast, &[KeyCode::ShiftLeft, KeyCode::ShiftRight]),
];

/// Подсказка, когда человечек встал (9.17).
pub(crate) const WALK_HINT: &str = "Ходьба: W A S D, Shift — бегом, пробел — прыжок, E — нажать кнопку, мышь с кнопкой — смотреть; U — снова полёт";

/// Нажать кнопку в мире, пока ходим (9.17б). В полёте это «вверх».
pub(crate) const USE_KEY: KeyCode = KeyCode::KeyE;

/// Подсказка героя 3D внизу экрана (Жн.23, Жн.16 в 3D).
pub(crate) const HERO_HINT: &str =
    "W A S D — идти, Shift — бегом, Пробел — прыжок, X — рывок, F — удар, мышь — оглядеться";

/// Удар героя 3D (Жн.16 в 3D).
pub(crate) const STRIKE_KEY: KeyCode = KeyCode::KeyF;

/// Рывок героя 3D (Жн.24), та же клавиша, что у рывка героя 2D.
pub(crate) const DASH_KEY: KeyCode = KeyCode::KeyX;

/// Шаг и бег человечка, м/с (9.17).
pub(crate) const WALK_SPEED: f32 = 1.6;
pub(crate) const RUN_SPEED: f32 = 4.5;

/// Ходьба (9.17): мышь поворачивает `camera` (без сдвига), клавиши дают скорость вдоль
/// земли по взгляду (м/с; вверх-вниз взгляда не важен) и прыжок (пробел; E при ходьбе
/// забирает «нажать», [`USE_KEY`]).
pub(crate) fn walk_wish(
    camera: &mut reyvec_sdf::Camera3D,
    input: &FlyInput,
    dt: f32,
) -> ([f32; 3], bool) {
    camera.fly(
        &FlyInput {
            forward: 0.0,
            right: 0.0,
            up: 0.0,
            ..*input
        },
        dt,
    );
    let flat = |v: glam::Vec3| glam::Vec3::new(v.x, 0.0, v.z).normalize_or_zero();
    let dir = flat(camera.forward()) * input.forward + flat(camera.right()) * input.right;
    let speed = if input.fast { RUN_SPEED } else { WALK_SPEED };
    let wish = dir.normalize_or_zero() * speed;
    (wish.to_array(), input.up > 0.0)
}

/// Перспектива ↔ плоская камера.
pub(crate) const TOGGLE_PROJECTION: KeyCode = KeyCode::Tab;

/// Поворот на пиксель движения мыши, радианы.
const LOOK_PER_PIXEL: f32 = 0.004;
/// Скорость полёта: по умолчанию, пределы и шаг колеса.
const SPEED: f32 = 4.0;
const SPEED_MIN: f32 = 0.25;
const SPEED_MAX: f32 = 200.0;
const SPEED_STEP: f32 = 1.25;

/// Что нажато для полёта и сколько мышь повернула с прошлого кадра.
#[derive(Clone, Debug)]
pub(crate) struct Fly {
    held: Vec<FlyMove>,
    /// Зажата кнопка мыши: движение мыши поворачивает камеру.
    pub looking: bool,
    look: [f32; 2],
    pub speed: f32,
    /// Во сколько раз камера за плечом героя дальше записанной в сцене (Жн.23).
    pub zoom: f32,
}

impl Default for Fly {
    fn default() -> Self {
        Self {
            held: Vec::new(),
            looking: false,
            look: [0.0; 2],
            speed: SPEED,
            zoom: 1.0,
        }
    }
}

impl Fly {
    /// Клавиша полёта: `true`, если она полёту нужна (её больше никто не получает).
    pub(crate) fn key(&mut self, code: KeyCode, down: bool) -> bool {
        let Some(m) = FLY_KEYS
            .iter()
            .find(|(_, keys)| keys.contains(&code))
            .map(|(m, _)| *m)
        else {
            return false;
        };
        self.held.retain(|h| *h != m);
        if down {
            self.held.push(m);
        }
        true
    }

    /// Мышь сдвинулась на `dx`, `dy` пикселей (y вниз).
    pub(crate) fn mouse(&mut self, dx: f64, dy: f64) {
        if self.looking {
            // Мышь вправо — взгляд вправо, мышь вверх — взгляд вверх.
            self.look[0] += dx as f32 * LOOK_PER_PIXEL;
            self.look[1] -= dy as f32 * LOOK_PER_PIXEL;
        }
    }

    /// Колесо: `steps` щелчков (плюс — быстрее).
    pub(crate) fn wheel(&mut self, steps: f64) {
        self.speed = (self.speed * SPEED_STEP.powf(steps as f32)).clamp(SPEED_MIN, SPEED_MAX);
        // Камера за плечом героя (Жн.23): колесо вперёд — ближе.
        self.zoom = (self.zoom * SPEED_STEP.powf(-steps as f32)).clamp(0.05, 20.0);
    }

    /// Всё отпущено (окно потеряло фокус или сцена сменилась).
    pub(crate) fn release(&mut self) {
        self.held.clear();
        self.looking = false;
        self.look = [0.0; 2];
    }

    /// Ввод полёта за кадр; поворот мышью копится между кадрами и здесь обнуляется.
    pub(crate) fn take(&mut self) -> FlyInput {
        let axis = |plus: FlyMove, minus: FlyMove| {
            f32::from(u8::from(self.held.contains(&plus)))
                - f32::from(u8::from(self.held.contains(&minus)))
        };
        let input = FlyInput {
            forward: axis(FlyMove::Forward, FlyMove::Back),
            right: axis(FlyMove::Right, FlyMove::Left),
            up: axis(FlyMove::Up, FlyMove::Down),
            fast: self.held.contains(&FlyMove::Fast),
            look: self.look,
            speed: self.speed,
        };
        self.look = [0.0; 2];
        input
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_make_axes_and_mouse_turns_only_while_held() {
        let mut f = Fly::default();
        assert!(f.key(KeyCode::KeyW, true));
        assert!(f.key(KeyCode::KeyA, true));
        assert!(f.key(KeyCode::ShiftLeft, true));
        assert!(!f.key(KeyCode::KeyZ, true), "Z полёту не нужна");
        f.mouse(100.0, 50.0);
        let i = f.take();
        assert_eq!((i.forward, i.right, i.up, i.fast), (1.0, -1.0, 0.0, true));
        assert_eq!(i.look, [0.0, 0.0], "без кнопки мыши взгляд не крутится");
        f.looking = true;
        f.mouse(100.0, 50.0);
        let i = f.take();
        assert!(i.look[0] > 0.0 && i.look[1] < 0.0);
        assert_eq!(f.take().look, [0.0, 0.0], "поворот отдаётся один раз");
        f.key(KeyCode::KeyW, false);
        assert_eq!(f.take().forward, 0.0);
        f.release();
        assert!(!f.take().fast);
    }

    #[test]
    fn walking_moves_along_the_ground_whatever_the_pitch() {
        let mut camera = reyvec_sdf::Camera3D {
            pitch: -1.0,
            ..Default::default()
        };
        let eye = camera.eye;
        let mut f = Fly::default();
        f.key(KeyCode::KeyW, true);
        let (wish, jump) = walk_wish(&mut camera, &f.take(), 0.1);
        assert_eq!(camera.eye, eye, "камера сама не сдвинулась");
        assert_eq!(wish[1], 0.0);
        let along = glam::Vec3::from(wish).length();
        assert!((along - WALK_SPEED).abs() < 1e-4, "{wish:?}");
        assert!(!jump);
        f.key(KeyCode::ShiftLeft, true);
        f.key(KeyCode::Space, true);
        let (wish, jump) = walk_wish(&mut camera, &f.take(), 0.1);
        assert!((glam::Vec3::from(wish).length() - RUN_SPEED).abs() < 1e-4);
        assert!(jump);
    }

    #[test]
    fn wheel_changes_speed_within_limits() {
        let mut f = Fly::default();
        f.wheel(1.0);
        assert!((f.speed - SPEED * SPEED_STEP).abs() < 1e-4);
        f.wheel(-100.0);
        assert_eq!(f.speed, SPEED_MIN);
        f.wheel(100.0);
        assert_eq!(f.speed, SPEED_MAX);
    }
}
