//! Клипы персонажа от Motif (`*.reyvec-clips.json`, версия 1; `docs/motif-morph.md`, часть 7).
//!
//! Motif уже посчитал кости, IK, сетки, параметры и физику: в файле только детали (фигуры)
//! и для каждого клипа на каждый кадр место, оттенок и `morph` каждой детали. Движку остаётся
//! добавить детали в набор фигур ([`load_clips_file`]) и каждый кадр взять экземпляры
//! ([`Clips::instances`]). Машина состояний (какой клип играть) — дело игры.

use crate::{GradientJson, MotifError, PIXELS_PER_UNIT, gradient, hex};
use kurbo::{Affine, BezPath};
use reyvec_vector::{Color, FillRule, Instance, Paint, Shape, ShapeId, ShapeSink};
use serde::Deserialize;
use std::collections::BTreeMap;

/// Прочитанный файл клипов: детали уже в наборе фигур.
#[derive(Clone, Debug)]
pub struct Clips {
    /// Холст Motif, с которого сняты клипы.
    pub board: String,
    /// Размер холста в единицах сцены (ширина, высота).
    pub size: (f64, f64),
    /// Кадров в секунду в дорожках.
    pub fps: f32,
    /// Детали в порядке рисования.
    pub parts: Vec<ClipPart>,
    pub clips: Vec<Clip>,
    /// Что пропущено (детали с ошибками) или нарисуется иначе.
    pub warnings: Vec<String>,
}

/// Деталь персонажа, уже добавленная в набор фигур. Если деталь не прочиталась, её нет в
/// наборе (`shape` = `None`) и в кадре она не рисуется, но порядок дорожек сохраняется.
#[derive(Clone, Debug)]
pub struct ClipPart {
    pub id: String,
    pub shape: Option<ShapeId>,
    /// Деталь гнётся: у неё несколько контуров и дорожка `morph`.
    pub bends: bool,
}

/// Клип: анимация Motif, запечённая покадрово.
#[derive(Clone, Debug)]
pub struct Clip {
    pub id: Option<String>,
    pub name: String,
    pub duration: f32,
    pub looped: bool,
    /// По дорожке на каждую деталь, в порядке [`Clips::parts`].
    pub tracks: Vec<Track>,
    pub events: Vec<ClipEvent>,
    pub sockets: Vec<Placed>,
    pub areas: Vec<Placed>,
}

/// Значения одной детали по кадрам. Одно значение — весь клип.
#[derive(Clone, Debug)]
pub struct Track {
    /// Из единиц детали в единицы холста (y вверх, 0 0 — левый нижний угол).
    pub transform: Vec<Affine>,
    pub tint: Vec<Color>,
    pub morph: Vec<f32>,
}

/// Событие клипа: имя, время в секундах и данные из Motif.
#[derive(Clone, Debug)]
pub struct ClipEvent {
    pub name: String,
    pub time: f32,
    pub data: BTreeMap<String, serde_json::Value>,
}

/// Точка крепления или область: имя, контур области (в единицах сцены) и место по кадрам.
#[derive(Clone, Debug)]
pub struct Placed {
    pub name: String,
    pub contours: Vec<BezPath>,
    pub transform: Vec<Affine>,
}

impl Clips {
    /// Клип по имени (как в Motif) или по стабильному id.
    pub fn clip(&self, name: &str) -> Option<&Clip> {
        self.clips
            .iter()
            .find(|c| c.name == name || c.id.as_deref() == Some(name))
    }

    /// Номера всех деталей в наборе: чтобы удалить их, когда персонаж больше не нужен.
    pub fn shape_ids(&self) -> impl Iterator<Item = ShapeId> + '_ {
        self.parts.iter().filter_map(|p| p.shape)
    }

    /// Сдвигает номера деталей на `first`: файл грузили в пачку (см. `ShapeLibrary::append`).
    pub fn offset_shapes(&mut self, first: u32) {
        for p in &mut self.parts {
            p.shape = p.shape.map(|s| s.offset(first));
        }
    }

    /// Экземпляры деталей в момент `time` клипа `clip`, в порядке рисования, поставленные
    /// преобразованием `place` (из единиц холста Motif в сцену). Скрытые детали (альфа 0)
    /// пропускаются.
    pub fn instances(&self, clip: &Clip, time: f32, place: Affine) -> Vec<Instance> {
        let (frame, f) = clip.frame_at(time, self.fps);
        self.parts
            .iter()
            .zip(&clip.tracks)
            .filter_map(|(part, track)| {
                let shape = part.shape?;
                let tint = lerp_color(at(&track.tint, frame), at(&track.tint, frame + 1), f);
                if tint.a <= 0.0 {
                    return None;
                }
                let a = at(&track.transform, frame).as_coeffs();
                let b = at(&track.transform, frame + 1).as_coeffs();
                let m = std::array::from_fn(|i| a[i] + (b[i] - a[i]) * f64::from(f));
                let morph = if track.morph.is_empty() {
                    0.0
                } else {
                    let (x, y) = (at(&track.morph, frame), at(&track.morph, frame + 1));
                    // Соседние контуры перетекают друг в друга; через голову не перескакиваем
                    // (иначе в середине кадра мелькнут все промежуточные формы).
                    if (y - x).abs() <= 1.0 {
                        x + (y - x) * f
                    } else {
                        x
                    }
                };
                Some(
                    Instance::new(shape, place * Affine::new(m))
                        .with_tint(tint)
                        .with_morph(morph),
                )
            })
            .collect()
    }
}

impl Clip {
    /// Номер кадра и доля пути до следующего в момент `time`: повторяющийся клип идёт по кругу,
    /// остальные после конца стоят на последнем кадре.
    pub fn frame_at(&self, time: f32, fps: f32) -> (usize, f32) {
        let duration = self.duration.max(0.0);
        let t = if self.looped && duration > 0.0 {
            time.rem_euclid(duration)
        } else {
            time.clamp(0.0, duration)
        };
        let x = (t * fps).max(0.0);
        let i = x.floor();
        (i as usize, x - i)
    }

    /// События, время которых попало в промежуток (`from`, `to`] — между прошлым кадром игры и
    /// этим. Повторяющийся клип, перешедший через конец, отдаёт и хвост, и начало.
    pub fn events_between(&self, from: f32, to: f32) -> Vec<&ClipEvent> {
        let d = self.duration;
        let hit = |a: f32, b: f32| {
            self.events
                .iter()
                .filter(move |e| e.time > a && e.time <= b)
        };
        if self.looped && d > 0.0 && to - from < d && (from / d).floor() < (to / d).floor() {
            let (a, b) = (from.rem_euclid(d), to.rem_euclid(d));
            let start = self.events.iter().filter(|e| e.time == 0.0 && b > 0.0);
            return hit(a, d).chain(start).chain(hit(0.0, b)).collect();
        }
        let (a, b) = if self.looped && d > 0.0 {
            (from.rem_euclid(d), to.rem_euclid(d))
        } else {
            (from, to)
        };
        hit(a, b).collect()
    }
}

fn at<T: Copy>(v: &[T], i: usize) -> T {
    v[i.min(v.len() - 1)]
}

fn lerp_color(a: Color, b: Color, f: f32) -> Color {
    Color {
        r: a.r + (b.r - a.r) * f,
        g: a.g + (b.g - a.g) * f,
        b: a.b + (b.b - a.b) * f,
        a: a.a + (b.a - a.a) * f,
    }
}

/// Читает файл `*.reyvec-clips.json` и добавляет детали в `library`.
pub fn load_clips_file(data: &[u8], library: &mut dyn ShapeSink) -> Result<Clips, MotifError> {
    let file: FileJson = serde_json::from_slice(data)?;
    if file.format != "reyvec-clips" {
        return Err(MotifError::Format(file.format));
    }
    if file.version != 1 {
        return Err(MotifError::Version(file.version));
    }
    if file.y != "up" {
        return Err(MotifError::Axis(file.y));
    }
    let mut warnings = Vec::new();
    if file.units.as_deref().is_some_and(|u| u != "px") {
        warnings.push(format!(
            "единицы «{}» не известны движку, считаем пикселями",
            file.units.as_deref().unwrap_or_default()
        ));
    }
    let unit = 1.0 / PIXELS_PER_UNIT;
    let scale = Affine::scale(unit);
    let to_scene = |m: [f64; 6]| scale * Affine::new(m) * scale.inverse();
    let fps = if file.fps > 0.0 { file.fps } else { 30.0 };
    let parts: Vec<ClipPart> = file
        .parts
        .iter()
        .map(|p| {
            let shape = match part(p, scale, library) {
                Ok(id) => Some(id),
                Err(e) => {
                    warnings.push(format!("деталь «{}» пропущена: {e}", p.id));
                    None
                }
            };
            ClipPart {
                id: p.id.clone(),
                shape,
                bends: p.contours.len() > 1,
            }
        })
        .collect();
    let mut clips = Vec::with_capacity(file.clips.len());
    for c in file.clips {
        if c.tracks.len() != parts.len() {
            warnings.push(format!(
                "клип «{}»: дорожек {}, а деталей {} — клип пропущен",
                c.name,
                c.tracks.len(),
                parts.len()
            ));
            continue;
        }
        let mut tracks = Vec::with_capacity(c.tracks.len());
        for (t, p) in c.tracks.into_iter().zip(&parts) {
            let tint: Option<Vec<Color>> = t.tint.iter().map(|s| hex(s)).collect();
            let (Some(tint), false, false) = (tint, t.transform.is_empty(), t.tint.is_empty())
            else {
                warnings.push(format!(
                    "клип «{}», деталь «{}»: дорожка не разобрана, деталь скрыта",
                    c.name, p.id
                ));
                tracks.push(Track {
                    transform: vec![Affine::IDENTITY],
                    tint: vec![Color::WHITE.with_alpha(0.0)],
                    morph: Vec::new(),
                });
                continue;
            };
            tracks.push(Track {
                transform: t.transform.into_iter().map(to_scene).collect(),
                tint,
                morph: t.morph,
            });
        }
        let placed = |list: Vec<PlacedJson>| -> Vec<Placed> {
            list.into_iter()
                .filter(|p| !p.transform.is_empty())
                .map(|p| Placed {
                    name: p.name,
                    contours: p
                        .contours
                        .iter()
                        .filter_map(|d| BezPath::from_svg(d).ok())
                        .map(|mut b| {
                            b.apply_affine(scale);
                            b
                        })
                        .collect(),
                    transform: p.transform.into_iter().map(to_scene).collect(),
                })
                .collect()
        };
        clips.push(Clip {
            id: c.id,
            name: c.name,
            duration: c.duration,
            looped: c.looped,
            tracks,
            events: c
                .events
                .into_iter()
                .map(|e| ClipEvent {
                    name: e.name,
                    time: e.time,
                    data: e.data,
                })
                .collect(),
            sockets: placed(c.sockets),
            areas: placed(c.areas),
        });
    }
    Ok(Clips {
        board: file.board,
        size: (file.size[0] * unit, file.size[1] * unit),
        fps,
        parts,
        clips,
        warnings,
    })
}

/// Добавляет одну деталь: жёсткую — обычной фигурой, гнущуюся — перетекающей.
fn part(p: &PartJson, scale: Affine, library: &mut dyn ShapeSink) -> Result<ShapeId, String> {
    let mut contours = Vec::with_capacity(p.contours.len());
    for (k, d) in p.contours.iter().enumerate() {
        let mut path =
            BezPath::from_svg(d).map_err(|e| format!("контур №{k} не разобрать: {e}"))?;
        path.apply_affine(scale);
        contours.push(path);
    }
    let rule = match p.fill_rule.as_deref() {
        None | Some("nonzero") => FillRule::NonZero,
        Some("evenodd") => FillRule::EvenOdd,
        Some(other) => return Err(format!("правило заливки «{other}» не известно")),
    };
    let paint = match &p.gradient {
        Some(g) => Paint::Gradient(gradient(g, scale)?),
        None => {
            let color = match &p.color {
                Some(c) => hex(c).ok_or_else(|| format!("цвет «{c}» не разобрать"))?,
                None => Color::WHITE,
            };
            Paint::Solid(color.with_alpha(color.a * p.alpha.unwrap_or(1.0)))
        }
    };
    match contours.len() {
        0 => Err("нет ни одного контура".into()),
        1 => library
            .add(Shape::fill_with(contours.remove(0), rule, paint))
            .map_err(|e| e.to_string()),
        _ => library
            .add_morph(&contours, rule, paint)
            .map_err(|e| e.to_string()),
    }
}

#[derive(Deserialize)]
struct FileJson {
    format: String,
    version: u32,
    #[serde(default = "crate::up")]
    y: String,
    #[serde(default)]
    units: Option<String>,
    #[serde(default)]
    board: String,
    #[serde(default)]
    size: [f64; 2],
    #[serde(default)]
    fps: f32,
    #[serde(default)]
    parts: Vec<PartJson>,
    #[serde(default)]
    clips: Vec<ClipJson>,
}

#[derive(Deserialize)]
struct PartJson {
    #[serde(default)]
    id: String,
    #[serde(default)]
    fill_rule: Option<String>,
    #[serde(default)]
    color: Option<String>,
    #[serde(default)]
    alpha: Option<f32>,
    #[serde(default)]
    gradient: Option<GradientJson>,
    contours: Vec<String>,
}

#[derive(Deserialize)]
struct ClipJson {
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    name: String,
    #[serde(default)]
    duration: f32,
    #[serde(default, rename = "loop")]
    looped: bool,
    #[serde(default)]
    tracks: Vec<TrackJson>,
    #[serde(default)]
    events: Vec<EventJson>,
    #[serde(default)]
    sockets: Vec<PlacedJson>,
    #[serde(default)]
    areas: Vec<PlacedJson>,
}

#[derive(Deserialize)]
struct TrackJson {
    #[serde(default)]
    transform: Vec<[f64; 6]>,
    #[serde(default)]
    tint: Vec<String>,
    #[serde(default)]
    morph: Vec<f32>,
}

#[derive(Deserialize)]
struct EventJson {
    name: String,
    time: f32,
    #[serde(default)]
    data: BTreeMap<String, serde_json::Value>,
}

#[derive(Deserialize)]
struct PlacedJson {
    name: String,
    #[serde(default)]
    contours: Vec<String>,
    #[serde(default)]
    transform: Vec<[f64; 6]>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use reyvec_vector::ShapeLibrary;

    const HERO: &[u8] = include_bytes!("../../../assets/motif/hero.reyvec-clips.json");

    fn library() -> ShapeLibrary {
        ShapeLibrary::new(0.001)
    }

    #[test]
    fn the_platformer_hero_from_motif_loads() {
        let mut lib = library();
        let hero = load_clips_file(HERO, &mut lib).expect("пример читается");
        let names: Vec<&str> = hero.clips.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["Idle", "Walk", "Run", "Jump"]);
        assert!(
            hero.parts.iter().all(|p| p.shape.is_some()),
            "{:?}",
            hero.warnings
        );
        assert_eq!(hero.size, (3.2, 3.84));
        let walk = hero.clip("Walk").unwrap();
        let a = hero.instances(walk, 0.0, Affine::IDENTITY);
        let b = hero.instances(walk, 0.25, Affine::IDENTITY);
        assert!(a.len() > 50 && a.len() <= hero.parts.len());
        // Ходьба двигает детали: хоть одна стоит в другом месте через четверть секунды.
        assert!(a.iter().zip(&b).any(|(x, y)| x.transform != y.transform));
        // Весь персонаж в пределах своего холста (с запасом на ноги на краю шага).
        for i in &a {
            let p = i.transform * kurbo::Point::ZERO;
            assert!(
                (-0.5..3.7).contains(&p.x) && (-0.5..4.3).contains(&p.y),
                "{p:?}"
            );
        }
    }

    fn tiny() -> &'static [u8] {
        br##"{"format":"reyvec-clips","version":1,"y":"up","units":"px","board":"A","size":[200,100],"fps":10,
          "parts":[
            {"id":"box","fill_rule":"nonzero","color":"#ffffff","alpha":1,"contours":["M 0 0 L 10 0 L 10 10 Z"]},
            {"id":"arm","contours":["M 0 0 L 10 0 L 10 10 Z","M 0 0 L 10 0 L 10 20 Z","M 0 0 L 10 0 L 10 30 Z"]},
            {"id":"bad","contours":["M x"]}],
          "clips":[{"name":"Go","duration":0.2,"loop":true,
            "tracks":[
              {"transform":[[1,0,0,1,0,0],[1,0,0,1,100,0],[1,0,0,1,200,0]],"tint":["#ff000080"]},
              {"transform":[[1,0,0,1,0,0]],"tint":["#ffffffff","#ffffff00","#ffffffff"],"morph":[0,2,1]},
              {"transform":[[1,0,0,1,0,0]],"tint":["#ffffffff"]}],
            "events":[{"name":"step","time":0,"data":{"foot":"left"}},{"name":"hit","time":0.15}],
            "sockets":[{"name":"hand","transform":[[1,0,0,1,50,50]]}],
            "areas":[{"name":"hurt","contours":["M 0 0 L 100 0 L 100 100 Z"],"transform":[[1,0,0,1,0,0]]}]}]}"##
    }

    #[test]
    fn tracks_interpolate_and_a_hidden_or_broken_part_is_not_drawn() {
        let mut lib = library();
        let c = load_clips_file(tiny(), &mut lib).unwrap();
        assert_eq!(c.warnings.len(), 1, "{:?}", c.warnings);
        assert!(c.parts[2].shape.is_none() && c.parts[1].bends);
        let go = &c.clips[0];
        // Полкадра: ящик посередине между 0 и 1 единицей (100 пикселей), рука полупрозрачна,
        // её morph идёт 0 → 2 через голову — стоит на 0.
        let half = c.instances(go, 0.05, Affine::IDENTITY);
        assert_eq!(half.len(), 2);
        assert!((half[0].transform.translation().x - 0.5).abs() < 1e-9);
        assert!((half[0].tint.a - 128.0 / 255.0).abs() < 1e-3);
        assert_eq!(half[1].morph, 0.0);
        // Кадр 1: рука скрыта альфой 0 — не рисуется.
        assert_eq!(c.instances(go, 0.1, Affine::IDENTITY).len(), 1);
        // Между кадрами 1 и 2 morph 2 → 1 — соседи, перетекают.
        let late = c.instances(go, 0.15, Affine::IDENTITY);
        assert!((late[1].morph - 1.5).abs() < 1e-6);
        assert_eq!(
            go.sockets[0].transform[0].translation(),
            kurbo::Vec2::new(0.5, 0.5)
        );
        assert_eq!(go.areas[0].contours.len(), 1);
    }

    #[test]
    fn events_fire_once_across_the_loop() {
        let mut lib = library();
        let c = load_clips_file(tiny(), &mut lib).unwrap();
        let go = &c.clips[0];
        let names = |a, b| {
            go.events_between(a, b)
                .iter()
                .map(|e| e.name.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(names(0.1, 0.16), ["hit"]);
        assert!(names(0.16, 0.19).is_empty());
        assert_eq!(
            names(0.19, 0.21),
            ["step"],
            "через конец круга: начало нового"
        );
        assert_eq!(names(0.14, 0.21), ["hit", "step"]);
        assert_eq!(go.events[0].data["foot"], "left");
    }

    #[test]
    fn wrong_files_are_refused() {
        let err = |json: &str| load_clips_file(json.as_bytes(), &mut library()).unwrap_err();
        assert!(matches!(
            err(r#"{"format":"reyvec-morph","version":1}"#),
            MotifError::Format(_)
        ));
        assert!(matches!(
            err(r#"{"format":"reyvec-clips","version":2}"#),
            MotifError::Version(2)
        ));
        assert!(matches!(
            err(r#"{"format":"reyvec-clips","version":1,"y":"down"}"#),
            MotifError::Axis(_)
        ));
    }
}
