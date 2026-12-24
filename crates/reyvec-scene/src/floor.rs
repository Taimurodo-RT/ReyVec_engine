//! Этаж из комнат по зерну (Жн.10).
//!
//! Файл этажа `.rfloor` называет комнату начала, комнату конца и комнаты-кусочки. Двери
//! кусочка ведут не в файл, а в сторону: `exit: (to: "@справа", point: "слева")`. По
//! зерну [`lay`] раскладывает на клетках дерево из 8–12 комнат: начало — в клетке
//! (0, 0), конец — самая дальняя тупиковая комната, остальные — случайные кусочки.
//! Открывая комнату, программа подставляет вместо `@справа` уровень соседа
//! ([`Floor::rewrite`]); дверь без соседа мир прячет (`spawn`: выход на `@…`). Уровень
//! комнаты этажа пишется `floors/hody.rfloor@42#3`: файл этажа, зерно, номер комнаты
//! ([`level`], [`parse_level`]) — так его понимают переходы и сохранение игры. Одно и то
//! же зерно — тот же этаж; [`Floor::map`] — граф этажа для карты мира (Жн.8).

use std::path::Path;

use serde::Deserialize;

use crate::SceneFile;
use crate::world_map::{MapLink, MapRoom, WorldMap};

/// Стороны двери: слева, справа, сверху, снизу.
pub const SIDES: [&str; 4] = ["слева", "справа", "сверху", "снизу"];
const STEP: [[i32; 2]; 4] = [[-1, 0], [1, 0], [0, 1], [0, -1]];

/// Сторона напротив.
pub fn opposite(side: usize) -> usize {
    [1, 0, 3, 2][side]
}

/// Файл этажа (`.rfloor`, RON).
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct FloorFile {
    /// Как назвать этаж на карте.
    #[serde(default)]
    pub name: String,
    /// Зерно: 0 — новое каждый раз.
    #[serde(default)]
    pub seed: u64,
    /// Сколько комнат: от и до (вместе с началом и концом).
    #[serde(default = "default_rooms")]
    pub rooms: (u32, u32),
    /// Комната начала и комната конца, пути от папки проекта.
    pub start: String,
    pub finish: String,
    /// Комнаты-кусочки между ними.
    pub pieces: Vec<String>,
}

fn default_rooms() -> (u32, u32) {
    (8, 12)
}

impl FloorFile {
    pub fn parse(text: &str) -> Result<Self, String> {
        ron::Options::default()
            .with_default_extension(ron::extensions::Extensions::IMPLICIT_SOME)
            .from_str(text)
            .map_err(|e| format!("файл этажа: {e}"))
    }
}

/// Комната этажа.
#[derive(Clone, Debug, PartialEq)]
pub struct FloorRoom {
    /// Уровень-кусочек, путь от папки проекта.
    pub piece: String,
    /// Клетка этажа: x вправо, y вверх.
    pub cell: [i32; 2],
    /// Соседи по сторонам [`SIDES`]: номера комнат.
    pub next: [Option<usize>; 4],
}

/// Этаж, разложенный по зерну.
#[derive(Clone, Debug, PartialEq)]
pub struct Floor {
    /// Файл этажа, путь от папки проекта.
    pub file: String,
    pub name: String,
    pub seed: u64,
    pub rooms: Vec<FloorRoom>,
    /// Комната конца (номер в `rooms`).
    pub finish: usize,
}

/// Разложить этаж. `doors(путь)` — какие двери-стороны есть у уровня.
pub fn lay(
    file: &FloorFile,
    seed: u64,
    doors: impl Fn(&str) -> [bool; 4],
) -> Result<Floor, String> {
    if file.pieces.is_empty() {
        return Err("файл этажа: нет ни одного кусочка в pieces".into());
    }
    let (lo, hi) = (file.rooms.0.max(2), file.rooms.1.max(file.rooms.0.max(2)));
    let mut rng = Rng(seed);
    let count = (lo + (rng.next() % u64::from(hi - lo + 1)) as u32) as usize;
    let start_doors = doors(&file.start);
    let finish_doors = doors(&file.finish);
    let piece_doors: Vec<[bool; 4]> = file.pieces.iter().map(|p| doors(p)).collect();
    let any_piece = |need: [bool; 4]| piece_doors.iter().any(|d| (0..4).all(|s| !need[s] || d[s]));
    // Растим дерево: к случайной комнате — сосед в свободной клетке. Вбок чаще, чем
    // вверх и вниз: этаж вытянут, как ходы.
    let mut cells: Vec<[i32; 2]> = vec![[0, 0]];
    let mut next: Vec<[Option<usize>; 4]> = vec![[None; 4]];
    let mut tries = 0;
    while cells.len() < count && tries < 10_000 {
        tries += 1;
        let a = (rng.next() % cells.len() as u64) as usize;
        let side = [0, 1, 1, 0, 1, 2, 3][(rng.next() % 7) as usize];
        let c = [cells[a][0] + STEP[side][0], cells[a][1] + STEP[side][1]];
        if cells.contains(&c) {
            continue;
        }
        // Комнате `a` нужна дверь на эту сторону.
        let mut need = next[a].map(|n| n.is_some());
        need[side] = true;
        let fits = if a == 0 {
            (0..4).all(|s| !need[s] || start_doors[s])
        } else {
            any_piece(need)
        };
        if !fits {
            continue;
        }
        let b = cells.len();
        cells.push(c);
        next.push([None; 4]);
        next[a][side] = Some(b);
        next[b][opposite(side)] = Some(a);
    }
    if cells.len() < 2 {
        return Err("этаж не раскладывается: у начала нет дверей в стороны".into());
    }
    // Конец — самая дальняя тупиковая комната (кроме начала), куда подходит его файл.
    let far = distances(&next);
    let finish = (1..cells.len())
        .filter(|&i| next[i].iter().flatten().count() == 1)
        .filter(|&i| (0..4).all(|s| next[i][s].is_none() || finish_doors[s]))
        .max_by_key(|&i| (far[i], std::cmp::Reverse(i)))
        .ok_or("этаж не раскладывается: у конца нет нужной двери")?;
    let mut rooms = Vec::with_capacity(cells.len());
    for (i, (&cell, &n)) in cells.iter().zip(&next).enumerate() {
        let piece = if i == 0 {
            file.start.clone()
        } else if i == finish {
            file.finish.clone()
        } else {
            let fit: Vec<usize> = (0..piece_doors.len())
                .filter(|&p| (0..4).all(|s| n[s].is_none() || piece_doors[p][s]))
                .collect();
            if fit.is_empty() {
                return Err(format!(
                    "этаж не раскладывается: нет кусочка для комнаты {i}"
                ));
            }
            file.pieces[fit[(rng.next() % fit.len() as u64) as usize]].clone()
        };
        rooms.push(FloorRoom {
            piece,
            cell,
            next: n,
        });
    }
    Ok(Floor {
        file: String::new(),
        name: if file.name.trim().is_empty() {
            "Этаж".into()
        } else {
            file.name.trim().to_owned()
        },
        seed,
        rooms,
        finish,
    })
}

/// Шагов от начала до каждой комнаты.
fn distances(next: &[[Option<usize>; 4]]) -> Vec<usize> {
    let mut far = vec![usize::MAX; next.len()];
    far[0] = 0;
    let mut queue = std::collections::VecDeque::from([0]);
    while let Some(a) = queue.pop_front() {
        for b in next[a].iter().flatten() {
            if far[*b] == usize::MAX {
                far[*b] = far[a] + 1;
                queue.push_back(*b);
            }
        }
    }
    far
}

/// Какие двери-стороны (`to: "@слева"`…) есть в уровне.
pub fn doors_of(scene: &SceneFile) -> [bool; 4] {
    let mut out = [false; 4];
    crate::world_map::walk(&scene.nodes, [0.0, 0.0], &mut |n, _| {
        if let Some(x) = &n.exit
            && let Some(side) = side_of(&x.to)
        {
            out[side] = true;
        }
    });
    out
}

/// Сторона двери `@справа`.
pub fn side_of(to: &str) -> Option<usize> {
    let s = to.trim().strip_prefix('@')?;
    SIDES.iter().position(|&x| x == s)
}

/// Уровень комнаты `room` этажа `file` с зерном `seed`: `floors/hody.rfloor@42#3`.
pub fn level(file: &str, seed: u64, room: usize) -> String {
    format!("{file}@{seed}#{room}")
}

/// Разобрать уровень этажа: файл, зерно (нет — новое), комната (нет — начало). Не
/// этаж (не `.rfloor`) — `None`.
pub fn parse_level(level: &str) -> Option<(&str, Option<u64>, usize)> {
    let (rest, room) = match level.rsplit_once('#') {
        Some((a, n)) => (a, n.parse().ok()?),
        None => (level, 0),
    };
    let (file, seed) = match rest.rsplit_once('@') {
        Some((f, z)) => (f, Some(z.parse().ok()?)),
        None => (rest, None),
    };
    file.ends_with(".rfloor").then_some((file, seed, room))
}

impl Floor {
    /// Прочитать файл этажа `file` (путь от папки проекта) и его кусочки и разложить по
    /// зерну; зерна нет — из файла, там 0 — новое по часам.
    pub fn load(project: &Path, file: &str, seed: Option<u64>) -> Result<Self, String> {
        let full = project.join(file);
        let text =
            std::fs::read_to_string(&full).map_err(|e| format!("{}: {e}", full.display()))?;
        let f = FloorFile::parse(&text)?;
        let doors = |p: &str| {
            let path = project.join(p);
            std::fs::read_to_string(&path)
                .ok()
                .and_then(|t| SceneFile::parse_in(&t, path.parent()).ok())
                .map_or([false; 4], |s| doors_of(&s))
        };
        let seed = match seed.unwrap_or(f.seed) {
            0 => std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(1, |d| d.as_nanos() as u64 % 1_000_000)
                .max(1),
            z => z,
        };
        let mut floor = lay(&f, seed, doors)?;
        floor.file = file.replace('\\', "/");
        Ok(floor)
    }

    /// Имя комнаты на карте и ключ «открыта»: своё у каждого зерна.
    pub fn key(&self, i: usize) -> String {
        format!("etazh.{}.{i}", self.seed)
    }

    /// Текст уровня комнаты `i`: двери-стороны ведут к соседям, дверь без соседа
    /// остаётся `@…` (мир её прячет).
    pub fn rewrite(&self, i: usize, text: &str) -> String {
        let Some(room) = self.rooms.get(i) else {
            return text.to_owned();
        };
        let mut out = text.to_owned();
        for (side, name) in SIDES.iter().enumerate() {
            if let Some(j) = room.next[side] {
                let to = level(&self.file, self.seed, j);
                out = out.replace(&format!("\"@{name}\""), &format!("{to:?}"));
            }
        }
        out
    }

    /// Граф этажа для карты (Жн.8): комната — клетка, связь — дверь. `bounds(путь)` —
    /// твёрдое уровня, чтобы место героя легло на карту.
    pub fn map(&self, bounds: impl Fn(&str) -> [[f64; 2]; 2]) -> WorldMap {
        let mut map = WorldMap::default();
        for (i, r) in self.rooms.iter().enumerate() {
            let name = if i == 0 {
                "Начало".to_owned()
            } else if i == self.finish {
                "Конец".to_owned()
            } else {
                format!("{}", i + 1)
            };
            map.rooms.push(MapRoom {
                path: self.key(i),
                name,
                at: [f64::from(r.cell[0]) * 2.0, f64::from(r.cell[1]) * 1.2],
                size: [1.8, 1.0],
                bounds: bounds(&r.piece),
                needs: Vec::new(),
            });
            for b in r.next.iter().flatten() {
                if *b > i {
                    map.links.push(MapLink { from: i, to: *b });
                }
            }
        }
        map
    }
}

/// Твёрдое уровня (описанный прямоугольник): для [`Floor::map`].
pub fn bounds_of(scene: &SceneFile) -> [[f64; 2]; 2] {
    crate::world_map::solid_bounds(scene)
}

/// Простой генератор (splitmix64): одно зерно — одна раскладка на любой машине.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file() -> FloorFile {
        FloorFile {
            name: String::new(),
            seed: 0,
            rooms: (8, 12),
            start: "s".into(),
            finish: "f".into(),
            pieces: vec!["a".into(), "b".into(), "lr".into()],
        }
    }

    fn doors(p: &str) -> [bool; 4] {
        match p {
            "lr" => [true, true, false, false],
            _ => [true; 4],
        }
    }

    /// Одно зерно — тот же этаж; 8–12 комнат, все связаны, двери взаимны и есть у
    /// кусочков, конец — тупик.
    #[test]
    fn floors_are_laid_by_seed() {
        let mut shapes = std::collections::HashSet::new();
        for seed in 1..60 {
            let f = lay(&file(), seed, doors).unwrap();
            assert_eq!(f, lay(&file(), seed, doors).unwrap(), "зерно {seed}");
            assert!((8..=12).contains(&f.rooms.len()), "{}", f.rooms.len());
            let far = distances(&f.rooms.iter().map(|r| r.next).collect::<Vec<_>>());
            assert!(far.iter().all(|&d| d != usize::MAX), "всё связано");
            for (i, r) in f.rooms.iter().enumerate() {
                for (s, n) in r.next.iter().enumerate() {
                    if let Some(j) = n {
                        assert_eq!(f.rooms[*j].next[opposite(s)], Some(i));
                        assert!(doors(&r.piece)[s], "у {} нет двери {}", r.piece, SIDES[s]);
                        let d = [
                            f.rooms[*j].cell[0] - r.cell[0],
                            f.rooms[*j].cell[1] - r.cell[1],
                        ];
                        assert_eq!(d, STEP[s]);
                    }
                }
            }
            assert_eq!(f.rooms[0].piece, "s");
            assert_eq!(f.rooms[f.finish].piece, "f");
            assert_eq!(f.rooms[f.finish].next.iter().flatten().count(), 1);
            shapes.insert(f.rooms.iter().map(|r| r.cell).collect::<Vec<_>>());
        }
        assert!(
            shapes.len() > 40,
            "зёрна дают разные этажи: {}",
            shapes.len()
        );
    }

    #[test]
    fn doors_lead_to_neighbours() {
        let mut f = lay(&file(), 7, doors).unwrap();
        f.file = "floors/x.rfloor".into();
        let r = &f.rooms[0];
        let side = r.next.iter().position(Option::is_some).unwrap();
        let j = r.next[side].unwrap();
        let text = format!("exit: (to: \"@{}\", point: \"x\")", SIDES[side]);
        let out = f.rewrite(0, &text);
        assert_eq!(
            out,
            format!("exit: (to: \"floors/x.rfloor@7#{j}\", point: \"x\")")
        );
        assert_eq!(
            parse_level(&level("f/a.rfloor", 42, 3)),
            Some(("f/a.rfloor", Some(42), 3))
        );
        assert_eq!(parse_level("f/a.rfloor"), Some(("f/a.rfloor", None, 0)));
        assert_eq!(parse_level("scenes/a.rscene"), None);
        let m = f.map(|_| [[-1.0, -1.0], [1.0, 1.0]]);
        assert_eq!(m.rooms.len(), f.rooms.len());
        assert_eq!(m.links.len(), f.rooms.len() - 1, "дерево");
    }

    /// Этаж витрины «Подземные ходы»: файл и кусочки читаются, этаж раскладывается.
    #[test]
    fn demo_floor_is_laid() {
        let dir = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../games/demo"));
        let f = Floor::load(dir, "floors/hody.rfloor", Some(42)).unwrap();
        assert_eq!(f.file, "floors/hody.rfloor");
        assert!((8..=12).contains(&f.rooms.len()));
        for r in &f.rooms {
            let text = std::fs::read_to_string(dir.join(&r.piece)).unwrap();
            SceneFile::parse_in(&text, dir.join(&r.piece).parent()).unwrap();
        }
    }
}
