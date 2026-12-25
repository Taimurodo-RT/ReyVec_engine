//! Карта мира (Жн.8): комнаты и связи между ними — из файлов уровней проекта.
//!
//! Комната — уровень с полем `map: (at, size, name)` (место на карте в клетках). Связь —
//! выход (`exit: (to: "scenes/…")`) из одной комнаты в другую. Что нужно, чтобы пройти,
//! — условия преград (`barrier`) комнаты, из которой ведёт выход. Карту строит один раз
//! [`world_map`]; где герой на карте — [`MapRoom::point`] по его месту в уровне.

use std::path::Path;

use crate::{NodeDesc, SceneFile};

/// Комната карты.
#[derive(Clone, Debug, PartialEq)]
pub struct MapRoom {
    /// Путь уровня от папки проекта, через `/`: `scenes/vitrina/hody-1.rscene`.
    pub path: String,
    pub name: String,
    /// Левый нижний угол и размер на карте, в клетках.
    pub at: [f64; 2],
    pub size: [f64; 2],
    /// Описанный прямоугольник твёрдого уровня: по нему место героя ложится на карту.
    pub bounds: [[f64; 2]; 2],
    /// Условия преград этой комнаты (Жн.4).
    pub needs: Vec<String>,
}

impl MapRoom {
    /// Место героя `pos` (в уровне) на карте.
    pub fn point(&self, pos: [f64; 2]) -> [f64; 2] {
        let [lo, hi] = self.bounds;
        let k = |i: usize| ((pos[i] - lo[i]) / (hi[i] - lo[i]).max(1e-9)).clamp(0.0, 1.0);
        [
            self.at[0] + k(0) * self.size[0],
            self.at[1] + k(1) * self.size[1],
        ]
    }
}

/// Связь: выход из комнаты `from` в комнату `to` (номера в [`WorldMap::rooms`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MapLink {
    pub from: usize,
    pub to: usize,
}

/// Станция (Жн.9): где она на карте и куда переходить к ней.
#[derive(Clone, Debug, PartialEq)]
pub struct MapStation {
    pub name: String,
    /// Комната (номер в [`WorldMap::rooms`]).
    pub room: usize,
    /// Имя предмета станции в уровне: там появится герой.
    pub point: String,
    /// Место на карте, в клетках.
    pub at: [f64; 2],
    /// Хаб (Жн.9): переход к нему — с карты откуда угодно.
    pub hub: bool,
}

/// Граф мира.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct WorldMap {
    pub rooms: Vec<MapRoom>,
    pub links: Vec<MapLink>,
    pub stations: Vec<MapStation>,
}

impl WorldMap {
    pub fn room(&self, path: &str) -> Option<usize> {
        self.rooms.iter().position(|r| r.path == path)
    }

    /// Дверь связи на карте (Жн.8): середина общей стены двух комнат и стоит ли стена
    /// вертикально (комнаты рядом по горизонтали). Комнаты не касаются — `None`.
    pub fn door(&self, link: &MapLink) -> Option<([f64; 2], bool)> {
        let (a, b) = (self.rooms.get(link.from)?, self.rooms.get(link.to)?);
        let near = |x: f64, y: f64| (x - y).abs() < 1e-6;
        let overlap = |a0: f64, a1: f64, b0: f64, b1: f64| {
            let (lo, hi) = (a0.max(b0), a1.min(b1));
            (hi > lo + 1e-6).then_some((lo + hi) * 0.5)
        };
        let (ax1, ay1) = (a.at[0] + a.size[0], a.at[1] + a.size[1]);
        let (bx1, by1) = (b.at[0] + b.size[0], b.at[1] + b.size[1]);
        for (x, ok) in [(ax1, near(ax1, b.at[0])), (a.at[0], near(a.at[0], bx1))] {
            if ok && let Some(y) = overlap(a.at[1], ay1, b.at[1], by1) {
                return Some(([x, y], true));
            }
        }
        for (y, ok) in [(ay1, near(ay1, b.at[1])), (a.at[1], near(a.at[1], by1))] {
            if ok && let Some(x) = overlap(a.at[0], ax1, b.at[0], bx1) {
                return Some(([x, y], false));
            }
        }
        None
    }

    /// Описанный прямоугольник всех комнат на карте.
    pub fn extent(&self) -> Option<[[f64; 2]; 2]> {
        self.rooms.iter().fold(None, |acc, r| {
            let lo = r.at;
            let hi = [r.at[0] + r.size[0], r.at[1] + r.size[1]];
            Some(match acc {
                None => [lo, hi],
                Some([a, b]) => [
                    [a[0].min(lo[0]), a[1].min(lo[1])],
                    [b[0].max(hi[0]), b[1].max(hi[1])],
                ],
            })
        })
    }
}

/// Ключ памяти игры: комната уже открыта (герой в ней был).
pub fn seen_key(path: &str) -> String {
    format!("map.seen.{path}")
}

/// Ключ памяти игры «игрок отметил комнату» (Жн.8): флажок на карте.
pub fn mark_key(path: &str) -> String {
    format!("map.mark.{path}")
}

/// Карта проекта из папки `project` (её `scenes/`, со вложенными). Уровень, который не
/// читается, пропускается.
pub fn world_map(project: &Path) -> WorldMap {
    let mut files = Vec::new();
    collect(&project.join("scenes"), &mut files);
    files.sort();
    let mut map = WorldMap::default();
    let mut exits: Vec<(usize, String)> = Vec::new();
    for file in files {
        let Ok(text) = std::fs::read_to_string(&file) else {
            continue;
        };
        let Ok(scene) = SceneFile::parse_in(&text, file.parent()) else {
            continue;
        };
        let Some(m) = &scene.map else {
            continue;
        };
        let path = relative(project, &file);
        let name = match (m.name.trim(), &scene.title) {
            ("", Some(t)) => t.clone(),
            ("", None) => file
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default(),
            (n, _) => n.to_owned(),
        };
        let room = map.rooms.len();
        let mut needs = Vec::new();
        let mut stations: Vec<(String, String, [f64; 2], bool)> = Vec::new();
        walk(&scene.nodes, [0.0, 0.0], &mut |n, at| {
            if let Some(st) = &n.station {
                stations.push((st.name.trim().to_owned(), n.name.clone(), at, st.hub));
            }
            if let Some(c) = &n.barrier {
                needs.push(c.clone());
            }
            if let Some(x) = &n.exit
                && !x.to.is_empty()
            {
                exits.push((room, x.to.replace('\\', "/")));
            }
        });
        let [lo, hi] = solid_bounds(&scene);
        let r = MapRoom {
            path,
            name,
            at: [m.at.0, m.at.1],
            size: [m.size.0.max(0.1), m.size.1.max(0.1)],
            bounds: [lo, hi],
            needs,
        };
        for (name, point, at, hub) in stations {
            map.stations.push(MapStation {
                name,
                room,
                point,
                at: r.point(at),
                hub,
            });
        }
        map.rooms.push(r);
    }
    for (from, to) in exits {
        if let Some(to) = map.room(&to)
            && !map
                .links
                .iter()
                .any(|l| (l.from, l.to) == (from, to) || (l.from, l.to) == (to, from))
        {
            map.links.push(MapLink { from, to });
        }
    }
    map
}

/// Описанный прямоугольник твёрдого уровня (все `solids`, с детьми); без твёрдого —
/// квадрат ±1.
pub fn solid_bounds(scene: &SceneFile) -> [[f64; 2]; 2] {
    let mut lo = [f64::INFINITY; 2];
    let mut hi = [f64::NEG_INFINITY; 2];
    walk(&scene.nodes, [0.0, 0.0], &mut |n, at| {
        for s in &n.solids {
            let c = [at[0] + s.at.0, at[1] + s.at.1];
            lo = [
                lo[0].min(c[0] - s.size.0 * 0.5),
                lo[1].min(c[1] - s.size.1 * 0.5),
            ];
            hi = [
                hi[0].max(c[0] + s.size.0 * 0.5),
                hi[1].max(c[1] + s.size.1 * 0.5),
            ];
        }
    });
    if lo[0].is_finite() {
        [lo, hi]
    } else {
        [[-1.0, -1.0], [1.0, 1.0]]
    }
}

/// Путь `file` от папки `project` через `/`.
pub fn relative(project: &Path, file: &Path) -> String {
    let full = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    let tail = match file.strip_prefix(project) {
        Ok(t) => t.to_path_buf(),
        // Один путь полный, другой от рабочей папки: сравнить полные.
        Err(_) => {
            let (dir, f) = (full(project), full(file));
            f.strip_prefix(&dir).map_or(f.clone(), Path::to_path_buf)
        }
    };
    tail.to_string_lossy().replace('\\', "/")
}

fn collect(dir: &Path, out: &mut Vec<std::path::PathBuf>) {
    let Ok(list) = std::fs::read_dir(dir) else {
        return;
    };
    for e in list.flatten() {
        let p = e.path();
        if p.is_dir() {
            collect(&p, out);
        } else if p.extension().is_some_and(|x| x == "rscene") {
            out.push(p);
        }
    }
}

pub(crate) fn walk(nodes: &[NodeDesc], base: [f64; 2], f: &mut impl FnMut(&NodeDesc, [f64; 2])) {
    for n in nodes {
        let at = [base[0] + n.at.0, base[1] + n.at.1];
        f(n, at);
        walk(&n.children, at, f);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rooms_and_links_come_from_the_level_files() {
        let dir = std::env::temp_dir().join(format!("reyvec-map-{}", std::process::id()));
        let scenes = dir.join("scenes");
        std::fs::create_dir_all(&scenes).unwrap();
        let level = |map: &str, exit: &str| {
            format!(
                r#"(format: "reyvec-scene", version: 1, title: "Комната", {map}
    nodes: [
        (name: "пол", solids: [(at: (0.0, -1.0), size: (4.0, 0.2))]),
        (name: "решётка", at: (1.0, 0.0), barrier: "has(\"klyuch\")", solids: [(at: (0.0, 0.0), size: (0.1, 1.0))]),
        (name: "выход", at: (1.8, -0.5), exit: (to: "{exit}", size: (0.3, 0.6))),
    ])"#
            )
        };
        std::fs::write(
            scenes.join("a.rscene"),
            level(
                "map: (at: (0, 0), size: (2, 1), name: \"Вход\"),",
                "scenes/b.rscene",
            ),
        )
        .unwrap();
        std::fs::write(
            scenes.join("b.rscene"),
            level("map: (at: (2, 0)),", "scenes/a.rscene"),
        )
        .unwrap();
        std::fs::write(scenes.join("c.rscene"), level("", "scenes/a.rscene")).unwrap();
        let m = world_map(&dir);
        std::fs::remove_dir_all(&dir).ok();
        let names: Vec<&str> = m.rooms.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(names, ["Вход", "Комната"], "уровень без map — не комната");
        assert_eq!(m.links, [MapLink { from: 0, to: 1 }], "связь одна на пару");
        assert_eq!(m.rooms[0].needs, ["has(\"klyuch\")"]);
        assert_eq!(m.extent(), Some([[0.0, 0.0], [3.0, 1.0]]));
        // Дверь — на общей стене «Входа» (0…2) и «Комнаты» (2…3), посередине высоты.
        assert_eq!(m.door(&m.links[0]), Some(([2.0, 0.5], true)));
        let r = &m.rooms[0];
        assert_eq!(r.bounds, [[-2.0, -1.1], [2.0, 0.5]]);
        let p = r.point([0.0, -0.3]);
        assert!(
            (p[0] - 1.0).abs() < 1e-9 && (p[1] - 0.5).abs() < 1e-9,
            "{p:?}"
        );
    }

    /// Витрина «Подземные ходы»: четыре комнаты, развилка связана с тремя.
    #[test]
    fn demo_tunnels_make_a_map() {
        let dir = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../games/demo"));
        let m = world_map(dir);
        let names: Vec<&str> = m.rooms.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(names, ["Вход", "Развилка", "Выход", "Кладовая ходов"]);
        let fork = m.room("scenes/vitrina/hody-2.rscene").unwrap();
        let near = m
            .links
            .iter()
            .filter(|l| l.from == fork || l.to == fork)
            .count();
        assert_eq!((m.links.len(), near), (3, 3), "{:?}", m.links);
        assert_eq!(m.rooms[fork].needs, ["has(\"klyuch_hody\")"]);
        let st: Vec<(&str, usize, bool)> = m
            .stations
            .iter()
            .map(|s| (s.name.as_str(), s.room, s.hub))
            .collect();
        assert_eq!(
            st,
            [("У входа", 0, true), ("У выхода", 2, false)],
            "вход — хаб"
        );
    }
}
