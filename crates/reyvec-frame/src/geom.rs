//! Простая геометрия столкновений, которую мир отдаёт наружу: прямоугольники уровня
//! и препятствия для частиц. Только данные, без физики.

/// Запас на сравнение краёв прямоугольников.
pub(crate) const EPS: f64 = 1e-7;

/// Прямоугольник со сторонами вдоль осей: от `min` до `max`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Aabb {
    pub min: [f64; 2],
    pub max: [f64; 2],
}

impl Aabb {
    /// Прямоугольник с серединой `center` и половинами сторон `half`.
    pub fn around(center: [f64; 2], half: [f64; 2]) -> Self {
        Self {
            min: [center[0] - half[0], center[1] - half[1]],
            max: [center[0] + half[0], center[1] + half[1]],
        }
    }

    /// Наименьший прямоугольник, в который входят все точки.
    pub fn of_points(points: impl IntoIterator<Item = [f64; 2]>) -> Option<Self> {
        let mut it = points.into_iter();
        let first = it.next()?;
        let mut b = Self {
            min: first,
            max: first,
        };
        for p in it {
            for (i, v) in p.into_iter().enumerate() {
                b.min[i] = b.min[i].min(v);
                b.max[i] = b.max[i].max(v);
            }
        }
        Some(b)
    }

    /// Середина.
    pub fn center(&self) -> [f64; 2] {
        [
            (self.min[0] + self.max[0]) * 0.5,
            (self.min[1] + self.max[1]) * 0.5,
        ]
    }

    /// Шире на `by` со всех сторон.
    pub fn grow(&self, by: f64) -> Self {
        Self {
            min: [self.min[0] - by, self.min[1] - by],
            max: [self.max[0] + by, self.max[1] + by],
        }
    }

    /// Пересекается ли с `other` (касание не считается).
    /// Точка внутри (или на краю).
    pub fn contains(&self, p: [f64; 2]) -> bool {
        p[0] >= self.min[0] && p[0] <= self.max[0] && p[1] >= self.min[1] && p[1] <= self.max[1]
    }

    pub fn overlaps(&self, other: &Self) -> bool {
        (0..2).all(|i| self.min[i] < other.max[i] - EPS && self.max[i] > other.min[i] + EPS)
    }
}

/// Твёрдый прямоугольник уровня.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Collider {
    pub aabb: Aabb,
    /// Платформа: держит только сверху, снизу и сбоку сквозь неё проходишь.
    pub oneway: bool,
    /// Номер, по которому персонаж узнаёт «свою» опору на следующем шаге.
    pub id: u64,
    /// На сколько сдвинулся за этот шаг (движущаяся платформа везёт стоящего на ней).
    pub moved: [f64; 2],
    /// Наклон (6.4): 0 — обычный прямоугольник. Иначе это склон, и число — на сколько
    /// он поднимается слева направо (меньше 0 — опускается): верх склона идёт по прямой
    /// от одного верхнего угла прямоугольника вниз на эту высоту у другого края. Ниже
    /// склона прямоугольник сплошной (столбик под склоном у уровня из тайлов). Склон
    /// держит только сверху.
    pub slope: f64,
}

impl Collider {
    /// Неподвижная твёрдая стена или пол.
    pub fn solid(aabb: Aabb) -> Self {
        Self {
            aabb,
            oneway: false,
            id: 0,
            moved: [0.0, 0.0],
            slope: 0.0,
        }
    }

    /// Неподвижный склон, поднимающийся слева направо на `rise` (меньше 0 —
    /// опускающийся).
    pub fn slope(aabb: Aabb, rise: f64) -> Self {
        Self {
            slope: rise,
            ..Self::solid(aabb)
        }
    }

    /// Неподвижная платформа, которая держит только сверху.
    pub fn oneway(aabb: Aabb) -> Self {
        Self {
            oneway: true,
            ..Self::solid(aabb)
        }
    }
}

/// Форма препятствия в координатах сцены.
#[derive(Clone, Debug, PartialEq)]
pub enum ObstacleShape {
    /// Прямоугольник: середина, направление его оси x (единичное), половины сторон и
    /// скругление углов (прямоугольник целиком — половины плюс скругление).
    Box {
        center: [f32; 2],
        axis: [f32; 2],
        half: [f32; 2],
        round: f32,
    },
    /// Капсула от `a` до `b` радиусом `r`: круг — `a == b`, тонкая линия — `r == 0`.
    Capsule { a: [f32; 2], b: [f32; 2], r: f32 },
    /// Выпуклый многоугольник, вершины против часовой стрелки.
    Poly(Vec<[f32; 2]>),
}

/// Препятствие для частиц.
#[derive(Clone, Debug, PartialEq)]
pub struct Obstacle {
    pub shape: ObstacleShape,
    /// Скорость, единиц в секунду, и вращение, радиан в секунду против часовой стрелки
    /// вокруг `pivot`.
    pub vel: [f32; 2],
    pub spin: f32,
    pub pivot: [f32; 2],
    /// Держит только сверху (доска).
    pub oneway: bool,
    /// Описанный прямоугольник.
    pub aabb: Aabb,
}
