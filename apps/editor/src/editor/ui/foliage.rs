//! Растительность кистью в уровне 3D (Ур.11, как Foliage у Unreal): значок «деревья»
//! под ручками. Кисть сажает копии выбранного вида по земле (случайно в круге, не ближе
//! промежутка друг к другу, с поворотом и разбросом размера), Ctrl или ластик убирает.
//! Копии пишутся в файл сцены списком мест (`foliage`), мазок — один шаг истории.
//!
//! Вид — сменный источник: готовая форма (ель, дерево, куст, камень), любой предмет
//! уровня («из выбранного», в том числе модель из «Ассетов»), позже — дерево генератора.

use egui::{Response, RichText, Ui};
use reyvec_space::HeightMap;

use super::super::shape_edit;
use super::super::theme::*;
use super::terrain::{ground_hit, tool_button};
use super::{Action, EditorUi, ShapeInfo, card};

/// Что помнит кисть растительности между кадрами.
pub(crate) struct FoliageUi {
    /// Режим «Растительность» включён: левая кнопка — кисть.
    pub on: bool,
    /// Ластик вместо посадки.
    pub erase: bool,
    /// Какой вид сажать (номер в `foliage`).
    pub kind: usize,
    /// Радиус кисти, м.
    pub radius: f32,
    /// Густота: копий на 100 м² за мазок.
    pub density: f32,
    /// Ближе этого (м) копии одного вида друг к другу не встают.
    pub spacing: f32,
    /// Разброс размера: 0,25 — от 0,75 до 1,25.
    pub spread: f32,
    /// Мазок идёт.
    stroke: Option<Stroke>,
    /// Простой генератор случайных чисел (xorshift): посадка не повторяет прошлую.
    seed: u64,
}

/// Мазок растительности: текст сцены с ним, сколько посажено и убрано, прошлая точка.
struct Stroke {
    text: String,
    added: usize,
    removed: usize,
    erase: bool,
    last: Option<[f32; 2]>,
}

impl Default for FoliageUi {
    fn default() -> Self {
        Self {
            on: false,
            erase: false,
            kind: 0,
            radius: 8.0,
            density: 4.0,
            spacing: 2.5,
            spread: 0.25,
            stroke: None,
            seed: 0x9E37_79B9_7F4A_7C15,
        }
    }
}

impl FoliageUi {
    /// Случайное число от 0 до 1.
    fn random(&mut self) -> f32 {
        let mut x = self.seed;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.seed = x;
        (x >> 40) as f32 / (1u64 << 24) as f32
    }
}

/// Готовые виды: имя, подсказка, материалы (имя, цвет) и форма. В форме `{0}`, `{1}` —
/// номера материалов по порядку, материал всего вида — первый.
/// Материалы готового вида: имя и цвет.
type Mats = &'static [(&'static str, [f64; 3])];

const PRESETS: &[(&str, &str, Mats, &str)] = &[
    (
        "Ель",
        "Ствол и конус хвои",
        &[("кора", [0.36, 0.25, 0.16]), ("хвоя", [0.16, 0.36, 0.18])],
        "Union(shapes: [Move(at: (0.0, 0.8, 0.0), shape: Cylinder(height: 1.6, radius: 0.18)), \
         Paint(material: {1}, shape: Move(at: (0.0, 2.6, 0.0), shape: Cone(height: 3.2, bottom: 1.3)))])",
    ),
    (
        "Дерево",
        "Ствол и круглая крона",
        &[("кора", [0.36, 0.25, 0.16]), ("листва", [0.30, 0.48, 0.20])],
        "Union(shapes: [Move(at: (0.0, 1.0, 0.0), shape: Cylinder(height: 2.0, radius: 0.2)), \
         Paint(material: {1}, shape: Move(at: (0.0, 2.8, 0.0), shape: Sphere(radius: 1.4)))])",
    ),
    (
        "Куст",
        "Невысокий шар листвы",
        &[("листва", [0.30, 0.48, 0.20])],
        "Move(at: (0.0, 0.35, 0.0), shape: Sphere(radius: 0.6))",
    ),
    (
        "Камень",
        "Скруглённый валун",
        &[("валун", [0.42, 0.41, 0.40])],
        "Move(at: (0.0, 0.2, 0.0), shape: Box(size: (1.0, 0.6, 0.8), round: 0.25))",
    ),
];

/// Текст сцены с новым готовым видом и номер вида.
pub(crate) fn add_preset(text: &str, preset: usize) -> Result<(String, usize), String> {
    let (name, _, mats, shape) = PRESETS.get(preset).ok_or("нет такого вида")?;
    let mut out = text.to_owned();
    let mut shape = (*shape).to_owned();
    for (i, (m, color)) in mats.iter().enumerate() {
        let (t, n) = shape_edit::ensure_material(&out, m, *color).map_err(|e| e.0)?;
        out = t;
        shape = shape.replace(&format!("{{{i}}}"), &n.to_string());
    }
    let kind = format!(
        "(name: {}, material: {}, shape: {shape}, items: [])",
        shape_edit::quoted(&name.to_lowercase()),
        shape_edit::quoted(mats[0].0)
    );
    let index = shape_edit::foliage_kinds(&out).len();
    let out = shape_edit::foliage_add_kind(&out, &kind).map_err(|e| e.0)?;
    Ok((out, index))
}

/// Текст сцены с новым видом из предмета уровня `object` (номер в `objects`): его форма
/// и материал. Ответ — текст и номер вида.
pub(crate) fn add_from_object(text: &str, object: usize) -> Result<(String, usize), String> {
    let root = shape_edit::parse(text).map_err(|e| e.0)?;
    let part = root.children.get(object).ok_or("нет такого предмета")?;
    let open = part.moved.ok_or("у предмета нет скобок")?;
    let shape = shape_text(text, open).ok_or("у предмета нет формы")?;
    let name = part
        .name
        .clone()
        .unwrap_or_else(|| shape_edit::label(&part.kind).to_owned());
    let material = shape_edit::read_string(text, Some(open), "material").unwrap_or_default();
    let kind = format!(
        "(name: {}, material: {}, shape: {shape}, items: [])",
        shape_edit::quoted(&name),
        shape_edit::quoted(&material)
    );
    let index = shape_edit::foliage_kinds(text).len();
    let out = shape_edit::foliage_add_kind(text, &kind).map_err(|e| e.0)?;
    Ok((out, index))
}

/// Текст поля `shape` предмета со скобкой `open`.
fn shape_text(text: &str, open: usize) -> Option<String> {
    let s = text.as_bytes();
    let f = super::super::ron_edit::fields(s, open)?
        .into_iter()
        .find(|f| f.name == "shape")?;
    Some(text[f.value].to_owned())
}

impl EditorUi {
    /// Кисть растительности включена и есть земля.
    pub(super) fn foliaging(&self, shape: &ShapeInfo) -> bool {
        self.world.foliage.on && shape.scene && shape.terrain.is_some()
    }

    /// Кнопки «сажать» и «ластик» в столбике у края окна.
    pub(super) fn foliage_tools(&mut self, ui: &mut Ui) {
        let f = &mut self.world.foliage;
        if tool_button(ui, "tree-pine", !f.erase)
            .on_hover_text("Сажать: копии вида встают по земле в круге кисти")
            .clicked()
        {
            f.erase = false;
        }
        if tool_button(ui, "eraser", f.erase)
            .on_hover_text("Убрать: копии вида в круге кисти пропадают (или Ctrl с посадкой)")
            .clicked()
        {
            f.erase = true;
        }
    }

    /// Мышь в окне уровня, пока включена кисть растительности. Ответ — мышь занята.
    pub(super) fn foliage_pointer(
        &mut self,
        ui: &Ui,
        response: &Response,
        shape: &ShapeInfo,
    ) -> bool {
        let Some(map) = shape.terrain.filter(|_| self.foliaging(shape)) else {
            if self.world.foliage.stroke.is_some() {
                self.finish_foliage(shape);
            }
            return false;
        };
        let kinds = shape_edit::foliage_kinds(shape.text);
        if response.hovered() && ui.input(|i| i.modifiers.alt) {
            let steps = ui.input(super::wheel_steps);
            if steps != 0.0 {
                let r = &mut self.world.foliage.radius;
                *r = (*r * 1.15f32.powf(steps)).clamp(1.0, 64.0);
            }
        }
        let held = response.is_pointer_button_down_on() && ui.input(|i| i.pointer.primary_down());
        let spot = response
            .hover_pos()
            .or_else(|| response.interact_pointer_pos())
            .and_then(|p| {
                let (o, d) = self.scene_ray(ui, shape, p);
                ground_hit(map, o, d, shape.camera.far)
            });
        let erase_now = self.world.foliage.erase || ui.input(|i| i.modifiers.command);
        if let Some(s) = spot {
            let color = if erase_now { BAD } else { GOOD };
            self.ground_ring(ui, shape, map, s, self.world.foliage.radius, color);
        }
        if !held {
            if self.world.foliage.stroke.is_some() {
                self.finish_foliage(shape);
            }
            return spot.is_some() || response.hovered();
        }
        let Some(s) = spot else { return true };
        if kinds.is_empty() {
            return true;
        }
        let kind = self.world.foliage.kind.min(kinds.len() - 1);
        let f = &mut self.world.foliage;
        let stroke = f.stroke.get_or_insert_with(|| Stroke {
            text: shape.text.to_owned(),
            added: 0,
            removed: 0,
            erase: erase_now,
            last: None,
        });
        let far = stroke
            .last
            .is_none_or(|l| ((l[0] - s.x).powi(2) + (l[1] - s.z).powi(2)).sqrt() > f.radius * 0.5);
        if !far {
            return true;
        }
        stroke.last = Some([s.x, s.z]);
        let erase = stroke.erase;
        let text = stroke.text.clone();
        let next = if erase {
            let (t, gone) = shape_edit::foliage_remove_near(&text, Some(kind), s.x, s.z, f.radius);
            if let Some(st) = f.stroke.as_mut() {
                st.removed += gone;
            }
            t
        } else {
            let water = shape_edit::terrain_water(&text).map(|w| w as f32);
            let have = shape_edit::foliage_items(&text, kind);
            let new = plant(f, map, &have, [s.x, s.z], water);
            let n = new.len();
            match shape_edit::foliage_add_items(&text, kind, &new) {
                Ok(t) => {
                    if let Some(st) = f.stroke.as_mut() {
                        st.added += n;
                    }
                    t
                }
                Err(e) => {
                    tracing::warn!("Растительность не записана: {e}");
                    text
                }
            }
        };
        if let Some(st) = f.stroke.as_mut() {
            st.text.clone_from(&next);
        }
        self.actions.push(Action::ShapeText {
            text: next,
            commit: false,
        });
        true
    }

    /// Кнопку отпустили: мазок — один шаг истории.
    fn finish_foliage(&mut self, shape: &ShapeInfo) {
        let Some(st) = self.world.foliage.stroke.take() else {
            return;
        };
        let name = shape_edit::foliage_kinds(shape.text)
            .get(self.world.foliage.kind)
            .map(|k| k.0.clone())
            .unwrap_or_default();
        let label = if st.erase {
            format!("растительность: убрано «{name}» {}", st.removed)
        } else {
            format!("растительность: «{name}» +{}", st.added)
        };
        self.actions.push(Action::TerrainStroke {
            text: st.text,
            label,
        });
    }

    /// Карточка «Растительность» в инспекторе.
    pub(super) fn foliage_card(&mut self, ui: &mut Ui, shape: &ShapeInfo) {
        let kinds = shape_edit::foliage_kinds(shape.text);
        let object = match self.world.shape_selected.as_slice() {
            [i] => Some(*i),
            _ => None,
        };
        let mut add: Option<Result<(String, usize), String>> = None;
        let f = &mut self.world.foliage;
        card(ui, "Растительность", |ui| {
            if kinds.is_empty() {
                ui.label(
                    RichText::new("Видов пока нет: добавьте готовый или из выбранного предмета")
                        .color(MUTED)
                        .size(FONT_SMALL),
                );
            }
            for (i, (name, n)) in kinds.iter().enumerate() {
                if ui
                    .selectable_label(f.kind == i, format!("{name} · {n}"))
                    .on_hover_text("Этот вид сажает кисть")
                    .clicked()
                {
                    f.kind = i;
                }
            }
            ui.add_space(GAP_S);
            ui.horizontal_wrapped(|ui| {
                for (i, (name, hint, _, _)) in PRESETS.iter().enumerate() {
                    if ui
                        .button(format!("+ {name}"))
                        .on_hover_text(*hint)
                        .clicked()
                    {
                        add = Some(add_preset(shape.text, i));
                    }
                }
            });
            if ui
                .add_enabled(
                    object.is_some(),
                    egui::Button::new("+ Из выбранного предмета"),
                )
                .on_hover_text(
                    "Форма и материал выбранного предмета станут видом: так сажают свою модель \
                     из «Ассетов»",
                )
                .on_disabled_hover_text("Сначала выберите предмет уровня щелчком или в иерархии")
                .clicked()
                && let Some(o) = object
            {
                add = Some(add_from_object(shape.text, o));
            }
            ui.add_space(GAP_S);
            ui.add(
                egui::Slider::new(&mut f.radius, 1.0..=64.0)
                    .logarithmic(true)
                    .text("радиус, м"),
            )
            .on_hover_text("Alt + колесо в окне — тоже радиус");
            ui.add(egui::Slider::new(&mut f.density, 0.5..=40.0).text("густота"))
                .on_hover_text("Сколько копий на 100 м² за мазок");
            ui.add(egui::Slider::new(&mut f.spacing, 0.3..=20.0).text("промежуток, м"))
                .on_hover_text("Ближе друг к другу копии одного вида не встают");
            ui.add(egui::Slider::new(&mut f.spread, 0.0..=0.6).text("разброс размера"))
                .on_hover_text("0,25 — копии от 0,75 до 1,25 размера");
            ui.label(
                RichText::new(
                    "Левая — сажать, Ctrl — убрать. Копии пишутся в файл сцены списком мест \
                     (foliage), Ctrl+Z отменяет мазок целиком",
                )
                .color(MUTED)
                .size(FONT_SMALL),
            );
        });
        match add {
            Some(Ok((text, kind))) => {
                self.world.foliage.kind = kind;
                self.actions.push(Action::ShapeText { text, commit: true });
            }
            Some(Err(e)) => tracing::warn!("Вид растительности не добавлен: {e}"),
            None => {}
        }
    }
}

/// Новые места копий вокруг (x, z): случайно в круге, по густоте, не ближе промежутка к
/// уже стоящим и друг к другу, на высоте земли и не под водой (`water` — её уровень).
fn plant(
    f: &mut FoliageUi,
    map: &HeightMap,
    have: &[[f32; 5]],
    at: [f32; 2],
    water: Option<f32>,
) -> Vec<[f32; 5]> {
    let r = f.radius;
    let area = std::f32::consts::PI * r * r;
    let want = ((f.density * area / 100.0).round() as usize).clamp(1, 200);
    let gap2 = f.spacing * f.spacing;
    let [x0, z0] = map.origin();
    let [sx, sz] = map.size();
    let mut out: Vec<[f32; 5]> = Vec::new();
    for _ in 0..want * 4 {
        if out.len() >= want {
            break;
        }
        let a = f.random() * std::f32::consts::TAU;
        let d = f.random().sqrt() * r;
        let (x, z) = (at[0] + d * a.cos(), at[1] + d * a.sin());
        if x < x0 || z < z0 || x > x0 + sx || z > z0 + sz {
            continue;
        }
        let y = map.height(x, z);
        if water.is_some_and(|w| y < w) {
            continue;
        }
        let near = |p: &[f32; 5]| (p[0] - x).powi(2) + (p[2] - z).powi(2) < gap2;
        if have.iter().any(near) || out.iter().any(near) {
            continue;
        }
        let turn = (f.random() * 360.0).round();
        let scale = 1.0 + (f.random() * 2.0 - 1.0) * f.spread;
        out.push([x, y, z, turn, scale]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCENE: &str = "(\n    format: \"reyvec-space\",\n    version: 1,\n    materials: [(name: \"трава\", color: (0.3, 0.5, 0.2))],\n    terrain: (\n        land: (chunks: (2, 2), shape: Flat(height: 1.0)),\n        layers: [(material: \"трава\")],\n    ),\n    objects: [\n        (name: \"пень\", material: \"трава\", at: (3.0, 1.0, 3.0), shape: Cylinder(height: 0.5, radius: 0.4)),\n    ],\n)\n";

    #[test]
    fn presets_and_strokes_plant_copies_on_the_ground() {
        let (text, kind) = add_preset(SCENE, 0).unwrap();
        assert_eq!(kind, 0);
        assert_eq!(
            shape_edit::foliage_kinds(&text),
            vec![("ель".to_owned(), 0)]
        );
        assert!(shape_edit::materials(&text).contains(&"хвоя".to_owned()));
        let scene =
            reyvec_space::SpaceScene::parse(&text).unwrap_or_else(|e| panic!("{e}\n{text}"));
        let map = scene.terrain().unwrap();
        let mut f = FoliageUi {
            density: 10.0,
            spacing: 2.0,
            ..FoliageUi::default()
        };
        let new = plant(&mut f, map, &[], [0.0, 0.0], None);
        assert!(
            plant(&mut f, map, &[], [0.0, 0.0], Some(2.0)).is_empty(),
            "под водой не сажает"
        );
        assert!(new.len() > 5, "посажено {}", new.len());
        for (i, p) in new.iter().enumerate() {
            assert!((p[1] - 1.0).abs() < 1e-4, "на земле");
            assert!(p[0].hypot(p[2]) <= f.radius + 1e-3, "в круге");
            for q in &new[..i] {
                assert!((p[0] - q[0]).hypot(p[2] - q[2]) >= 2.0 - 1e-3, "промежуток");
            }
        }
        let planted = shape_edit::foliage_add_items(&text, 0, &new).unwrap();
        assert_eq!(shape_edit::foliage_items(&planted, 0).len(), new.len());
        let scene = reyvec_space::SpaceScene::parse(&planted).unwrap();
        assert_eq!(scene.object_count(), 1 + new.len());
        let (cut, gone) = shape_edit::foliage_remove_near(&planted, Some(0), 0.0, 0.0, 100.0);
        assert_eq!(gone, new.len());
        assert!(shape_edit::foliage_items(&cut, 0).is_empty());
        // Свой вид из предмета уровня: форма и материал пня.
        let (own, k) = add_from_object(&planted, 0).unwrap();
        assert_eq!(k, 1);
        assert_eq!(shape_edit::foliage_kinds(&own)[1].0, "пень");
        reyvec_space::SpaceScene::parse(&own).unwrap();
    }
}
