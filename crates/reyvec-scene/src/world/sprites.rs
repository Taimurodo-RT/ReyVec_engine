//! Герои из листов кадров (Дм.1в): какое движение и какой кадр показывать.

use super::*;
use crate::sprite::SpriteSet;
use reyvec_vector::{Bitmap, ImageId, ImageInstance};

/// Картинки мира (листы кадров): номер в списке — [`ImageId`] в снимке.
#[derive(Resource, Default)]
pub(super) struct Images(pub(super) Arc<Vec<Arc<Bitmap>>>);

impl Images {
    /// Номер уже взятой картинки с именем `name` (путь файла).
    pub(super) fn named(&self, name: &str) -> Option<u32> {
        self.0.iter().position(|b| b.name == name).map(|i| i as u32)
    }

    /// Номер картинки в списке; новая — в конец.
    pub(super) fn index(&mut self, b: &Arc<Bitmap>) -> u32 {
        let at = match self.0.iter().position(|x| x.key == b.key) {
            Some(i) => i,
            None => {
                Arc::make_mut(&mut self.0).push(b.clone());
                self.0.len() - 1
            }
        };
        at as u32
    }
}

/// Предмет без своих фигур рисуется значком из таблицы предметов (Жн.2).
#[derive(Component, Clone, Copy, Debug)]
pub(crate) struct ItemPicture {
    pub(super) image: u32,
    /// Ширина и высота на сцене, середина — в месте предмета.
    pub(super) size: [f64; 2],
    pub(super) smooth: bool,
}

impl ItemPicture {
    /// Значок `path` (PNG) высотой `height`: картинка берётся один раз на мир.
    pub(super) fn load(images: &mut Images, path: &str, height: f64) -> Result<Self, String> {
        let (image, [w, h]) = match images.named(path) {
            Some(i) => {
                let b = &images.0[i as usize];
                (i, [b.width, b.height])
            }
            None => {
                let bytes =
                    std::fs::read(path).map_err(|e| format!("не прочитать {path} ({e})"))?;
                let b = Arc::new(crate::sprite::decode_png(path, &bytes)?);
                let size = [b.width, b.height];
                (images.index(&b), size)
            }
        };
        Ok(Self {
            image,
            size: [height * f64::from(w) / f64::from(h), height],
            // Мелкий рисунок — пиксельный, без сглаживания.
            smooth: w.max(h) > 64,
        })
    }

    pub(super) fn item(&self, g: &GlobalPlacement) -> ImageInstance {
        let [w, h] = self.size;
        ImageInstance {
            image: ImageId(self.image),
            uv: [0.0, 0.0, 1.0, 1.0],
            transform: g.affine * Affine::new([w, 0.0, 0.0, h, -w * 0.5, -h * 0.5]),
            tint: flashed(Color::WHITE, g.flash),
            smooth: self.smooth,
        }
    }
}

/// Герой рисуется кадрами листов (Дм.1в).
#[derive(Component, Clone, Debug)]
pub struct HeroSprite {
    pub set: Arc<SpriteSet>,
    /// Номер картинки листа у каждого движения (по порядку [`SpriteSet::moves`]).
    pub(super) images: Vec<u32>,
    /// Что показывается и сколько секунд.
    pub now: usize,
    pub time: f64,
    /// Половина высоты героя: ноги на `-half` от его середины.
    pub(super) half: f64,
    /// Удар (номер взмаха) и ранение (неуязвимость росла) — с начала движения.
    swings: u32,
    hurt: bool,
    invulnerable: f64,
}

impl HeroSprite {
    pub(super) fn new(set: Arc<SpriteSet>, images: Vec<u32>, half: f64) -> Self {
        Self {
            set,
            images,
            now: 0,
            time: 0.0,
            half,
            swings: 0,
            hurt: false,
            invulnerable: 0.0,
        }
    }

    /// Название движения, которое показывается.
    pub fn showing(&self) -> &str {
        &self.set.moves[self.now].name
    }

    /// Номер кадра, который показывается.
    pub fn frame(&self) -> u32 {
        self.set.moves[self.now].frame_at(self.time)
    }

    /// Шаг на `dt` секунд: движение по состоянию героя.
    pub(super) fn step(&mut self, p: &Player, dt: f64) {
        // Новое ранение: неуязвимость выросла.
        if p.health.invulnerable > self.invulnerable + 1e-9 {
            self.hurt = true;
            self.restart("урон");
        }
        self.invulnerable = p.health.invulnerable;
        let swung = p.fighter.swings != self.swings;
        self.swings = p.fighter.swings;
        let name = if p.health.hp == 0 {
            "повержен"
        } else if self.hurt && !self.set.moves[self.now].done(self.time) && self.set.has("урон")
        {
            "урон"
        } else if p.anim.attacking() {
            if swung {
                self.restart("бьёт");
            }
            "бьёт"
        } else {
            p.anim.clip().label()
        };
        if name != "урон" {
            self.hurt = false;
        }
        let want = self.set.find(name);
        if want != self.now {
            self.now = want;
            self.time = 0.0;
        } else {
            self.time += dt;
        }
    }

    fn restart(&mut self, name: &str) {
        self.now = self.set.find(name);
        self.time = 0.0;
    }

    /// Кадр в снимке: место героя `g` (с отражением, когда смотрит влево).
    pub(super) fn item(&self, g: &GlobalPlacement) -> Option<ImageInstance> {
        let m = &self.set.moves[self.now];
        let image = *self.images.get(self.now)?;
        let [fw, fh] = m.frame_size();
        if fw == 0 || fh == 0 {
            return None;
        }
        let h = self.set.height;
        let w = h * f64::from(fw) / f64::from(fh);
        let x0 = -self.set.feet[0] * w;
        let y0 = -self.half - self.set.feet[1] * h;
        let mut uv = m.uv(m.frame_at(self.time));
        if self.set.faces == crate::sprite::Faces::Left {
            uv.swap(0, 2);
        }
        Some(ImageInstance {
            image: ImageId(image),
            uv,
            transform: g.affine * Affine::new([w, 0.0, 0.0, h, x0, y0]),
            tint: flashed(Color::WHITE, g.flash),
            smooth: self.set.smooth,
        })
    }
}

/// Кадры героев из листов: после шага логики (взят его `dt`).
pub(super) fn sprite_frames(phys: Res<PhysicsRes>, mut q: Query<(&Player, &mut HeroSprite)>) {
    let dt = phys.step_dt;
    for (p, mut s) in &mut q {
        s.step(p, dt);
    }
}
