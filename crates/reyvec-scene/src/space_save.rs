//! Сохранение объёма (шаг С.2г, `docs/world-merge.md`): тела и детали логики сцены
//! «3D» в файле сохранения листа.
//!
//! Сохраняет лист (F5 в сцене «из файла»): объём живёт в своём потоке, поэтому лист
//! просит его состояние через общую почту ([`crate::bridge::Post::ask_space_save`]), а
//! при загрузке кладёт туда состояние объёма; поток объёма берёт его в ближайшем
//! проходе ([`SpacePhysics::serve_post`]).
//!
//! Тело и деталь узнаются по номеру и имени предмета: другое имя на том же месте — файл
//! сцены «3D» с тех пор поменяли, и сохранение объёма не подходит.

use glam::Vec3;
use serde::{Deserialize, Serialize};

use super::SpacePhysics;
use super::parts::PartKind;

/// Состояние объёма для файла сохранения.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SpaceSave {
    #[serde(default)]
    pub bodies: Vec<Body3State>,
    #[serde(default)]
    pub parts: Vec<Part3State>,
    /// Свойства предметов (С.2д): номер предмета, имя и все его свойства, если они есть.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub props: Vec<(
        usize,
        String,
        std::collections::BTreeMap<String, crate::Prop>,
    )>,
    /// Спрятанные скриптом предметы (С.6): номер и имя.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hidden: Vec<(usize, String)>,
}

/// Тело: номер предмета в файле «3D», его имя, место, поворот (`[x, y, z, w]`),
/// скорость и вращение.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Body3State {
    pub object: usize,
    pub name: String,
    pub at: [f32; 3],
    pub rot: [f32; 4],
    pub vel: [f32; 3],
    pub spin: [f32; 3],
}

/// Деталь логики: номер предмета, имя и что у неё меняется.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Part3State {
    pub object: usize,
    pub name: String,
    /// Кнопка: нажата ли (переключатель, плита).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pressed: Option<bool>,
    /// Дверь: насколько открыта и открывается ли.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub door: Option<(f32, bool)>,
    /// Лента или мотор: включены ли.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on: Option<bool>,
    /// Мотор: нынешний поворот, градусы.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn: Option<[f32; 3]>,
}

impl SpacePhysics {
    /// Состояние объёма сейчас.
    pub fn save(&self) -> SpaceSave {
        let bodies = self
            .bodies
            .iter()
            .filter_map(|&(object, id)| {
                let (at, rot) = self.world.place(id)?;
                Some(Body3State {
                    object,
                    name: self.names.get(object).cloned().unwrap_or_default(),
                    at,
                    rot,
                    vel: self.world.velocity(id)?,
                    spin: self.world.spin(id)?,
                })
            })
            .collect();
        let parts = self
            .parts
            .iter()
            .map(|p| {
                let mut s = Part3State {
                    object: p.object,
                    name: p.name.clone(),
                    pressed: None,
                    door: None,
                    on: None,
                    turn: None,
                };
                match p.kind {
                    PartKind::Button { pressed, .. } => s.pressed = Some(pressed),
                    PartKind::Door {
                        amount, opening, ..
                    } => s.door = Some((amount, opening)),
                    PartKind::Belt { on, .. } => s.on = Some(on),
                    PartKind::Motor { on, turn, .. } => {
                        s.on = Some(on);
                        s.turn = Some(turn.to_array());
                    }
                }
                s
            })
            .collect();
        let props = self.scripts.as_ref().map_or_else(Vec::new, |s| {
            s.props
                .iter()
                .enumerate()
                .filter(|(_, p)| !p.is_empty())
                .map(|(i, p)| (i, self.names[i].clone(), p.clone()))
                .collect()
        });
        let hidden = self
            .hidden()
            .into_iter()
            .map(|i| (i, self.names[i].clone()))
            .collect();
        SpaceSave {
            bodies,
            parts,
            props,
            hidden,
        }
    }

    /// Кладёт сохранение поверх объёма. Ошибка — сцена «3D» поменялась после
    /// сохранения; тогда объём не тронут.
    pub fn load(&mut self, s: &SpaceSave) -> Result<(), String> {
        let changed = |name: &str| {
            format!(
                "в сцене «3D» нет предмета «{name}» на его месте — файл поменялся после сохранения"
            )
        };
        let mut bodies = Vec::with_capacity(s.bodies.len());
        for b in &s.bodies {
            let found = self.bodies.iter().find(|(o, _)| *o == b.object);
            match found {
                Some(&(_, id)) if self.names.get(b.object) == Some(&b.name) => {
                    bodies.push((id, b));
                }
                _ => return Err(changed(&b.name)),
            }
        }
        let mut parts = Vec::with_capacity(s.parts.len());
        for p in &s.parts {
            match self.parts.iter().position(|q| q.object == p.object) {
                Some(k) if self.parts[k].name == p.name => parts.push((k, p)),
                _ => return Err(changed(&p.name)),
            }
        }
        for (object, name, _) in &s.props {
            if self.names.get(*object) != Some(name) {
                return Err(changed(name));
            }
        }
        for (object, name) in &s.hidden {
            if self.names.get(*object) != Some(name) {
                return Err(changed(name));
            }
        }
        if let Some(sys) = self.scripts.as_mut() {
            sys.load_props(&s.props);
        }
        // Спрятанное — ровно как в сохранении.
        for object in 0..self.hidden.len() {
            self.set_hidden(object, s.hidden.iter().any(|(o, _)| *o == object));
        }
        self.sync_pools();
        for (id, b) in bodies {
            self.world.set_body(id, b.at, b.rot, b.vel, b.spin);
        }
        for (k, p) in parts {
            let id = self.parts[k].id;
            match &mut self.parts[k].kind {
                PartKind::Button { pressed, .. } => {
                    if let Some(v) = p.pressed {
                        *pressed = v;
                    }
                }
                PartKind::Door {
                    amount, opening, ..
                } => {
                    if let Some((a, o)) = p.door {
                        *amount = a.clamp(0.0, 1.0);
                        *opening = o;
                    }
                }
                PartKind::Belt { velocity, on } => {
                    if let Some(v) = p.on {
                        *on = v;
                    }
                    let v = if *on { *velocity } else { Vec3::ZERO };
                    self.world.set_belt(id, v.to_array());
                }
                PartKind::Motor { on, turn, .. } => {
                    if let Some(v) = p.on {
                        *on = v;
                    }
                    if let Some(t) = p.turn {
                        *turn = Vec3::from(t);
                    }
                }
            }
            // Двери и моторы сразу на свои места.
            if let Some((at, turn)) = self.parts[k].place() {
                let rot = super::shapes::xyzw(super::shapes::quat(turn));
                self.world.move_kinematic_turned(id, at.to_array(), rot);
            }
        }
        // Отложенные провода прошлой игры не нужны; связи с сюжетом считаются заново.
        self.pending.clear();
        self.forget_story_answers();
        // Разбуженные тела сразу уходят из неподвижного рисования.
        self.settle(false);
        Ok(())
    }

    /// Почта (С.2г): ответить листу, который сохраняет, и взять сохранение объёма,
    /// которое лист загрузил. Зовётся потоком объёма на каждом проходе. `true` — объём
    /// загружен.
    pub fn serve_post(&mut self) -> bool {
        let Some(mail) = self.mail.clone() else {
            return false;
        };
        let post = &mail.post;
        post.serve_space(|| self.save());
        let Some(s) = post.take_space_load() else {
            return false;
        };
        match self.load(&s) {
            Ok(()) => true,
            Err(e) => {
                post.problem(format!("сохранение объёма: {e}"));
                false
            }
        }
    }
}
