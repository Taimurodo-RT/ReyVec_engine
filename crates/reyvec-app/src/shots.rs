//! Камеры уровня (Кам.1): какая камера показывает сцену «3D» и плавный переход между
//! ними. Камера включается скриптом (`scene.camera("имя")`) или зоной: пока ноги героя в
//! её коробке, кадр показывает она. Без того и другого — камера игры (за плечом героя
//! или полёт). Переход — та же плавная смесь, что у «поднести к лицу» (И.7в).

use glam::Vec3;
use reyvec_sdf::Camera3D;
use reyvec_sdf::camera3d::Projection;
use reyvec_space::Camera3Entry;

/// Какую камеру уровня показывать: номер в списке и время перехода, если его назвал
/// скрипт. Скрипт важнее зоны; из нескольких зон, где стоит герой, — самая маленькая.
/// Имени, которого нет среди камер, нет и в кадре (камера игры).
pub(crate) fn pick(
    cameras: &[Camera3Entry],
    script: Option<&(String, Option<f32>)>,
    feet: Option<[f32; 3]>,
) -> (Option<usize>, Option<f32>) {
    if let Some((name, time)) = script {
        return (cameras.iter().position(|c| c.name == *name), *time);
    }
    let zone = feet.and_then(|feet| {
        cameras
            .iter()
            .enumerate()
            .filter_map(|(i, c)| c.zone.filter(|z| z.contains(feet)).map(|z| (i, z.volume())))
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(i, _)| i)
    });
    (zone, None)
}

/// Кадр камеры уровня: с места `eye` на `look_at` или, у `follow`, на голову героя.
pub(crate) fn view(c: &Camera3Entry, head: Option<Vec3>) -> Camera3D {
    let eye = Vec3::from(c.eye);
    let target = match head {
        Some(h) if c.follow => h,
        _ => Vec3::from(c.look_at),
    };
    let mut cam = Camera3D::looking_at(eye, target);
    cam.projection = Projection::Perspective { fov_y: c.fov_y() };
    cam
}

/// Что сейчас показывает кадр и переход от прошлой камеры.
#[derive(Clone, Debug, Default)]
pub(crate) struct Shots {
    /// Камера уровня в кадре (номер); `None` — камера игры.
    active: Option<usize>,
    /// Откуда идёт переход и сколько он длится; `None` — перехода нет.
    from: Option<(Camera3D, f32)>,
    /// Сколько секунд прошло с начала перехода.
    t: f32,
    /// Что кадр показал в прошлый раз.
    shown: Option<Camera3D>,
}

impl Shots {
    /// Показывает ли кадр не камеру игры: камеру уровня или переход к ней либо от неё.
    /// Тогда камера игры живёт отдельно от кадра.
    pub(crate) fn showing(&self) -> bool {
        self.active.is_some() || self.from.is_some()
    }

    /// Камера уровня в кадре (не в переходе обратно к игре).
    pub(crate) fn fixed(&self) -> bool {
        self.active.is_some()
    }

    /// Шаг на `dt` секунд. `want` — что выбрал [`pick`], `play` — камера игры в этот
    /// кадр, `head` — голова героя (для `follow`). Вернёт кадр, если его показывает не
    /// камера игры; `None` — показывать `play` как есть.
    pub(crate) fn step(
        &mut self,
        cameras: &[Camera3Entry],
        want: (Option<usize>, Option<f32>),
        play: Camera3D,
        head: Option<Vec3>,
        dt: f32,
    ) -> Option<Camera3D> {
        let (next, time) = want;
        let next = next.filter(|&i| i < cameras.len());
        if next != self.active {
            // Время перехода: названное скриптом, иначе той камеры уровня, к которой
            // идём (обратно к игре — той, от которой уходим).
            let blend = time
                .or_else(|| {
                    next.or(self.active)
                        .and_then(|i| cameras.get(i))
                        .map(|c| c.blend)
                })
                .unwrap_or(0.0)
                .max(0.0);
            let start = self.shown.unwrap_or(play);
            self.from = (blend > 0.0).then_some((start, blend));
            self.t = 0.0;
            self.active = next;
            match next {
                Some(i) => tracing::info!("Камера уровня: «{}»", cameras[i].name),
                None => tracing::info!("Камера уровня: снова камера игры"),
            }
        }
        let target = match self.active {
            Some(i) => view(&cameras[i], head),
            None => play,
        };
        let out = match self.from {
            Some((from, blend)) => {
                self.t = (self.t + dt).min(blend);
                let k = self.t / blend;
                if k >= 1.0 {
                    self.from = None;
                }
                crate::close_up::blend(&from, &target, k * k * (3.0 - 2.0 * k))
            }
            None => target,
        };
        if self.showing() {
            self.shown = Some(out);
            Some(out)
        } else {
            self.shown = None;
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use reyvec_space::CameraBox;

    fn cam(name: &str, eye: [f32; 3], zone: Option<([f32; 3], [f32; 3])>) -> Camera3Entry {
        Camera3Entry {
            name: name.into(),
            eye,
            look_at: [0.0, 1.0, 0.0],
            zone: zone.map(|(at, size)| CameraBox { at, size }),
            blend: 1.0,
            ..Camera3Entry::default()
        }
    }

    /// Скрипт важнее зоны, из двух зон — меньшая, вне зон — камера игры.
    #[test]
    fn script_beats_zone_and_small_zone_beats_big() {
        let cams = [
            cam(
                "двор",
                [0.0, 5.0, 10.0],
                Some(([0.0; 3], [20.0, 10.0, 20.0])),
            ),
            cam(
                "комната",
                [2.0, 2.0, 2.0],
                Some(([0.0; 3], [4.0, 4.0, 4.0])),
            ),
            cam("ворота", [9.0, 3.0, 0.0], None),
        ];
        assert_eq!(pick(&cams, None, Some([1.0, 0.0, 1.0])), (Some(1), None));
        assert_eq!(pick(&cams, None, Some([8.0, 0.0, 0.0])), (Some(0), None));
        assert_eq!(pick(&cams, None, Some([50.0, 0.0, 0.0])), (None, None));
        assert_eq!(pick(&cams, None, None), (None, None));
        let s = ("ворота".to_owned(), Some(2.0));
        assert_eq!(
            pick(&cams, Some(&s), Some([1.0, 0.0, 1.0])),
            (Some(2), Some(2.0))
        );
        let s = ("нет такой".to_owned(), None);
        assert_eq!(pick(&cams, Some(&s), Some([1.0, 0.0, 1.0])), (None, None));
    }

    /// Переход к камере уровня плавный и кончается на ней; обратно — снова плавно, а
    /// после — кадр отдаёт камера игры.
    #[test]
    fn blend_goes_there_and_back() {
        let cams = [cam("ворота", [10.0, 3.0, 0.0], None)];
        let play = Camera3D::looking_at(Vec3::new(0.0, 2.0, 5.0), Vec3::ZERO);
        let mut s = Shots::default();
        assert_eq!(s.step(&cams, (None, None), play, None, 0.1), None);
        let half = s.step(&cams, (Some(0), None), play, None, 0.5).unwrap();
        assert!(half.eye.x > 0.5 && half.eye.x < 9.5, "{:?}", half.eye);
        let there = s.step(&cams, (Some(0), None), play, None, 0.6).unwrap();
        assert!((there.eye - Vec3::new(10.0, 3.0, 0.0)).length() < 1e-4);
        assert!(s.fixed());
        let back = s.step(&cams, (None, None), play, None, 0.5).unwrap();
        assert!(back.eye.x > 0.5 && back.eye.x < 9.5, "{:?}", back.eye);
        // Переход кончился — кадр снова отдаёт камера игры.
        assert_eq!(s.step(&cams, (None, None), play, None, 0.6), None);
        assert!(!s.showing());
    }

    /// Время от скрипта важнее записанного у камеры; 0 — переход сразу.
    #[test]
    fn script_time_zero_cuts_at_once() {
        let cams = [cam("ворота", [10.0, 3.0, 0.0], None)];
        let play = Camera3D::default();
        let mut s = Shots::default();
        let cut = s
            .step(&cams, (Some(0), Some(0.0)), play, None, 0.016)
            .unwrap();
        assert!((cut.eye - Vec3::new(10.0, 3.0, 0.0)).length() < 1e-4);
    }

    /// Сцену перечитали, камер стало меньше: прежний номер не роняет программу.
    #[test]
    fn fewer_cameras_after_reload_do_not_panic() {
        let two = [
            cam("а", [10.0, 3.0, 0.0], None),
            cam("б", [0.0, 3.0, 10.0], None),
        ];
        let one = [cam("а", [10.0, 3.0, 0.0], None)];
        let play = Camera3D::default();
        let mut s = Shots::default();
        s.step(&two, (Some(1), None), play, None, 2.0);
        s.step(&one, (None, None), play, None, 0.1);
        s.step(&one, (Some(5), None), play, None, 0.1);
        assert!(s.step(&[], (None, None), play, None, 5.0).is_some() || !s.showing());
    }

    /// `follow`: камера стоит на месте, но смотрит на голову героя.
    #[test]
    fn follow_camera_looks_at_the_hero() {
        let mut c = cam("башня", [0.0, 10.0, 0.0], None);
        c.follow = true;
        let head = Vec3::new(5.0, 1.5, 0.0);
        let v = view(&c, Some(head));
        assert_eq!(v.eye, Vec3::new(0.0, 10.0, 0.0));
        assert!(v.forward().dot((head - v.eye).normalize()) > 0.999);
        // Без героя — на look_at.
        let v = view(&c, None);
        assert!(
            v.forward()
                .dot((Vec3::new(0.0, 1.0, 0.0) - v.eye).normalize())
                > 0.999
        );
    }

    /// Угол обзора из файла попадает в кадр; 0 — как у игры.
    #[test]
    fn fov_comes_from_the_file() {
        let mut c = cam("узкая", [0.0, 2.0, 5.0], None);
        c.fov = 30.0;
        let Projection::Perspective { fov_y } = view(&c, None).projection else {
            panic!("нужна перспектива");
        };
        assert!((fov_y - 30f32.to_radians()).abs() < 1e-5);
        c.fov = 0.0;
        let Projection::Perspective { fov_y } = view(&c, None).projection else {
            panic!("нужна перспектива");
        };
        assert!((fov_y - reyvec_sdf::camera3d::DEFAULT_FOV_Y).abs() < 1e-5);
    }
}
