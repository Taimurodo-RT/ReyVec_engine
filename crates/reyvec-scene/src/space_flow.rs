//! Текущая вода 3D (10.20, способ 4 плана): высотное поле «виртуальных труб»
//! ([`reyvec_water::Pipes`]) слоем над картой высот. Клетка воды стоит в точке карты
//! (через одну, две… точки), дно клетки — высота земли там. Родники льют, вода стекает
//! по склонам в низины; правка земли сразу меняет дно — выкопанный канал уводит реку.
//! Вода, дошедшая до моря (10.19), уходит в него: клетки с дном ниже уровня моря
//! сухие.
//!
//! Рисуется вода как вторая карта высот: в каждой точке — верх воды, где она есть, и
//! «глубоко под землёй» в сухих точках (тогда земля всегда ближе). Эту карту лучи
//! видеокарты проходят тем же лучом по пирамиде, что и землю ([`Flow::surface`]).

use std::sync::Arc;

use reyvec_terrain::{
    FlowDesc, HeightDesc, HeightMap, HeightShape, LayerRule, POINTS, TerrainRays,
};
use reyvec_water::Pipes;

/// Вода тоньше этого — сухо (для рисования).
pub const WET: f32 = 0.01;
/// Насколько ниже самой низкой земли стоят сухие точки карты воды, м.
const DRY_BELOW: f32 = 1.0;
/// Слов раздела лучей для воды (карта воды мельче земли).
const WORDS: usize = 1 << 18;

/// Текущая вода над картой высот.
#[derive(Clone, Debug)]
pub struct Flow {
    pipes: Pipes,
    /// Сколько точек карты высот на клетку воды.
    every: usize,
    /// Уровень моря: клетки с дном ниже — сухие (вода ушла в море).
    sea: Option<f32>,
    /// Карта для рисования: точки — клетки воды.
    surface: HeightMap,
    material: u32,
}

impl Flow {
    /// Вода над картой `map`: материал сцены `material`, уровень моря `sea`.
    pub fn new(
        desc: &FlowDesc,
        map: &HeightMap,
        material: u32,
        sea: Option<f32>,
    ) -> Result<Self, String> {
        let step = map.step();
        let every = (desc.cell / step).round();
        if !(1.0..=64.0).contains(&every) || (every * step - desc.cell).abs() > 1e-3 {
            return Err(format!(
                "текущая вода: клетка {} м должна быть шагом земли ({step} м), умноженным на 1, 2, 3…",
                desc.cell
            ));
        }
        let every = every as usize;
        let [pw, ph] = map.points();
        let (nx, nz) = ((pw - 1) / every + 1, (ph - 1) / every + 1);
        let cell = desc.cell;
        let [ox, oz] = map.origin();
        // Середина клетки — точка карты.
        let mut pipes = Pipes::new((ox - 0.5 * cell, oz - 0.5 * cell), cell, (nx, nz));
        let chunks = |n: usize| (n - 1).div_ceil(POINTS).max(1) as u32;
        let surface_desc = HeightDesc {
            at: Some([ox, oz]),
            chunks: [chunks(nx), chunks(nz)],
            step: cell,
            shape: HeightShape::Flat { height: 0.0 },
        };
        let surface = HeightMap::new(&surface_desc, vec![LayerRule::default()])
            .map_err(|e| format!("текущая вода: {e}"))?;
        let mut flow = Flow {
            pipes: Pipes::new((0.0, 0.0), 1.0, (1, 1)),
            every,
            sea,
            surface,
            material,
        };
        pipes.set_ground(&flow.ground(map));
        for f in &desc.fill {
            pipes.fill((f.from[0], f.from[1]), (f.to[0], f.to[1]), f.level);
        }
        for s in &desc.springs {
            if !(s.rate.is_finite() && s.rate >= 0.0) {
                return Err("текущая вода: родник льёт не меньше 0 м³/с".into());
            }
            pipes.add_spring((s.at[0], s.at[1]), s.rate);
        }
        flow.pipes = pipes;
        flow.drain();
        Ok(flow)
    }

    /// Дно клеток: высота карты в точках через `every`.
    fn ground(&self, map: &HeightMap) -> Vec<f32> {
        let [nx, nz] = self.pipes_size_for(map);
        let mut out = Vec::with_capacity(nx * nz);
        for j in 0..nz {
            for i in 0..nx {
                out.push(map.point((i * self.every) as isize, (j * self.every) as isize));
            }
        }
        out
    }

    fn pipes_size_for(&self, map: &HeightMap) -> [usize; 2] {
        let [pw, ph] = map.points();
        [(pw - 1) / self.every + 1, (ph - 1) / self.every + 1]
    }

    /// Карта высот поменялась (правка, вырез): новое дно, вода течёт по нему.
    pub fn set_ground(&mut self, map: &HeightMap) {
        let g = self.ground(map);
        self.pipes.set_ground(&g);
        self.drain();
    }

    /// Шаг воды на `dt` секунд.
    pub fn step(&mut self, dt: f32) {
        self.pipes.step(dt);
        self.drain();
    }

    /// Вода у моря уходит в море.
    fn drain(&mut self) {
        let Some(sea) = self.sea else {
            return;
        };
        let [nx, nz] = self.pipes.size();
        for j in 0..nz {
            for i in 0..nx {
                if self.pipes.ground()[j * nx + i] < sea && self.pipes.depth(i, j) > 0.0 {
                    self.pipes.set_depth(i, j, 0.0);
                }
            }
        }
    }

    pub fn pipes(&self) -> &Pipes {
        &self.pipes
    }

    /// Точка в текущей воде? Верх воды и глубина.
    pub fn sample(&self, at: [f32; 3]) -> Option<reyvec_water::Sample> {
        self.pipes.sample(at)
    }

    /// Мокрых клеток.
    pub fn wet(&self) -> usize {
        let [nx, nz] = self.pipes.size();
        (0..nz)
            .flat_map(|j| (0..nx).map(move |i| (i, j)))
            .filter(|&(i, j)| self.pipes.depth(i, j) > WET)
            .count()
    }

    /// Раздел лучей для рисования: верх воды в мокрых точках, глубоко под землёй в
    /// сухих.
    pub fn surface(&mut self) -> Arc<TerrainRays> {
        let [nx, nz] = self.pipes.size();
        let ground = self.pipes.ground().to_vec();
        let low = ground.iter().copied().fold(f32::INFINITY, f32::min) - DRY_BELOW;
        let [sw, sh] = self.surface.points();
        for j in 0..sh {
            for i in 0..sw {
                let y = if i < nx && j < nz {
                    let d = self.pipes.depth(i, j);
                    if d > WET { ground[j * nx + i] + d } else { low }
                } else {
                    low
                };
                self.surface.set_point(i, j, y);
            }
        }
        self.surface.take_dirty();
        Arc::new(TerrainRays::new(&self.surface, &[self.material], WORDS))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use reyvec_terrain::SpringDesc;

    fn slope() -> HeightMap {
        // Склон вниз по x: 10 см на метр, поперёк — ложбинка к середине.
        let d: HeightDesc =
            ron::from_str("(chunks: (2, 1), step: 0.5, shape: Flat(height: 0.0))").unwrap();
        let mut m = HeightMap::new(&d, Vec::new()).unwrap();
        let [w, h] = m.points();
        for j in 0..h {
            for i in 0..w {
                let [x, z] = m.point_xz(i, j);
                m.set_point(i, j, -0.1 * x + 0.02 * z.abs());
            }
        }
        m.take_dirty();
        m
    }

    fn desc(springs: Vec<SpringDesc>) -> FlowDesc {
        FlowDesc {
            material: "вода".into(),
            cell: 1.0,
            springs,
            fill: Vec::new(),
        }
    }

    #[test]
    fn spring_runs_down_the_slope_and_into_the_sea() {
        let map = slope();
        let spring = SpringDesc {
            at: [-25.0, 0.0],
            rate: 0.5,
        };
        let mut f = Flow::new(&desc(vec![spring]), &map, 3, Some(-4.0)).unwrap();
        assert_eq!(f.pipes().size(), [128, 64]);
        for _ in 0..60 * 40 {
            f.step(1.0 / 60.0);
        }
        // Вода дошла вниз по склону (x растёт — земля ниже) и не залезла вверх.
        let wet = |x: f32, z: f32| f.sample([x, map.height(x, z) + 0.001, z]).is_some();
        assert!(wet(-25.0, 0.0), "у родника");
        assert!(wet(5.0, 0.0), "ниже по склону");
        assert!(!wet(-31.0, 20.0), "выше родника сбоку — сухо");
        // У моря (дно ниже −4 м: x > 40) сухо: вода ушла в море.
        assert!(!wet(50.0, 0.0));
        // Раздел лучей: луч сверху над ручьём видит воду, над сушей — нет.
        let rays = f.surface();
        let down = |x: f32, z: f32| {
            rays.hit([x, 30.0, z], [0.0, -1.0, 0.0], 100.0)
                .map(|h| 30.0 - h.t)
        };
        let top = down(-10.0, 0.0).unwrap();
        assert!(top > map.height(-10.0, 0.0), "верх воды над дном: {top}");
        assert!(down(-31.0, 20.0).unwrap() < map.height(-31.0, 20.0) - 0.5);
        assert_eq!(
            rays.hit([-10.0, 30.0, 0.0], [0.0, -1.0, 0.0], 100.0)
                .unwrap()
                .material,
            3
        );
    }

    #[test]
    fn a_dug_canal_takes_the_water() {
        let mut map = slope();
        let mut f = Flow::new(
            &desc(vec![SpringDesc {
                at: [-25.0, 0.0],
                rate: 0.5,
            }]),
            &map,
            0,
            None,
        )
        .unwrap();
        for _ in 0..60 * 10 {
            f.step(1.0 / 60.0);
        }
        let side = [-25.0, 11.0];
        let wet = |f: &Flow, map: &HeightMap| {
            f.sample([side[0], map.height(side[0], side[1]) + 0.001, side[1]])
                .is_some()
        };
        assert!(!wet(&f, &map), "в стороне сухо");
        // Канал от родника вбок, всё глубже к концу.
        for k in 0..13 {
            map.apply(&reyvec_terrain::TerrainEdit::Brush {
                brush: reyvec_terrain::Brush::Lower,
                at: [-25.0, 0.0, k as f32],
                radius: 1.5,
                strength: 0.3 + 0.1 * k as f32,
            });
        }
        f.set_ground(&map);
        for _ in 0..60 * 10 {
            f.step(1.0 / 60.0);
        }
        assert!(wet(&f, &map), "вода ушла в канал");
        // Клетка не кратна шагу — ошибка.
        let mut bad = desc(Vec::new());
        bad.cell = 0.7;
        assert!(Flow::new(&bad, &map, 0, None).is_err());
    }
}
