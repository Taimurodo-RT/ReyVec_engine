//! Отладочный показ сцены 2D (9.19): что видит физика и куда идут провода логики.
//!
//! Отрезки форм, сочленений и касаний даёт физика
//! ([`reyvec_game::physics::Physics::debug_lines`]). Сцена добавляет то, чего Rapier не
//! знает: прямоугольники героев и врагов (у них свой контроллер), кнопки и зоны, провода
//! от предмета к цели (только что сработавший светится) и подписи деталей логики с их
//! состоянием.

use super::signals::Sender;
use super::*;
use crate::Signal;
use reyvec_game::debug_view::{DebugKind, DebugLines, Line2};

/// Длина стрелки касания, единиц сцены (герой ростом около 0,28).
const CONTACT_LEN: f32 = 0.06;

/// Сколько последних срабатываний узлов держит показ (Ил.3).
const NODE_LOG: usize = 256;

/// Провод светится столько шагов логики после сигнала (секунда).
const WIRE_FLASH_STEPS: u64 = 60;

/// Отладочный показ сцены 2D.
#[derive(Clone, Debug, Default)]
pub struct SceneDebug {
    pub lines: DebugLines<Line2>,
    /// Над деталью логики: где и что написать — имя и состояние.
    pub labels: Vec<([f32; 2], String)>,
    /// Номер шага логики в момент показа: по нему считается «N с назад».
    pub step: u64,
    /// Журнал игры (ЛК.7): последние сигналы, от старых к новым (не больше 64).
    pub signals: Vec<SignalNote>,
    /// Бегущий сигнал (Ил.3): последние сработавшие узлы поведений `.rlogic` с шагом
    /// логики, от старых к новым. Пока показ включён, скрипты узлов собраны со следом.
    pub nodes: Vec<(u64, reyvec_script::NodeHit)>,
}

/// Строка журнала игры: кто, на каком шаге и какой сигнал подал, и какие провода этот
/// сигнал слушают.
#[derive(Clone, Debug, PartialEq)]
pub struct SignalNote {
    pub step: u64,
    /// Имя предмета; пустое, если предмет без имени или его уже нет.
    pub who: String,
    pub signal: Signal,
    /// Провода предмета на этот сигнал: имя цели и действие. Цель по метке пишется
    /// как `#метка`. Собирается по проводам, какие у предмета есть сейчас.
    pub wires: Vec<(String, crate::WireAction)>,
}

fn rect(out: &mut Vec<Line2>, a: Aabb, kind: DebugKind) {
    let [x0, y0] = a.min.map(|v| v as f32);
    let [x1, y1] = a.max.map(|v| v as f32);
    let p = [[x0, y0], [x1, y0], [x1, y1], [x0, y1]];
    for i in 0..4 {
        out.push(Line2 {
            a: p[i],
            b: p[(i + 1) % 4],
            kind,
        });
    }
}

fn center(g: &GlobalPlacement) -> [f32; 2] {
    let c = g.affine.translation();
    [c.x as f32, c.y as f32]
}

impl SceneWorld {
    /// Отладочный показ (9.19): формы физики, касания, герои, кнопки, зоны, провода и
    /// подписи. Считается только по запросу (F6 в песочнице).
    pub fn debug_view(&mut self) -> SceneDebug {
        let mut lines = self
            .world
            .resource::<PhysicsRes>()
            .physics
            .debug_lines(CONTACT_LEN);
        let mut labels = Vec::new();

        let mut q = self.world.query::<&Player>();
        for p in q.iter(&self.world) {
            rect(
                &mut lines.lines,
                p.body.bounds(&p.tuning),
                DebugKind::Walker,
            );
        }
        let mut q = self.world.query::<(&Zone, &GlobalPlacement)>();
        for (z, g) in q.iter(&self.world) {
            rect(&mut lines.lines, z.area(g), DebugKind::Sensor);
        }
        let mut q = self
            .world
            .query::<(&Button, &GlobalPlacement, &Placement, Option<&Name>)>();
        for (b, g, p, name) in q.iter(&self.world) {
            rect(&mut lines.lines, b.area(g, p), DebugKind::Sensor);
            if let Some(n) = name {
                let state = if b.pressed {
                    "нажата"
                } else {
                    "отпущена"
                };
                labels.push((center(g), format!("{}: {state}", n.as_str())));
            }
        }
        let mut q = self
            .world
            .query::<(&Door, &GlobalPlacement, Option<&Name>)>();
        for (d, g, name) in q.iter(&self.world) {
            if let Some(n) = name {
                let state = match (d.open, d.want) {
                    (o, _) if o >= 1.0 => "открыта",
                    (o, _) if o <= 0.0 && !d.want => "закрыта",
                    (_, true) => "открывается",
                    _ => "закрывается",
                };
                labels.push((center(g), format!("{}: {state}", n.as_str())));
            }
        }

        // Таймер, счётчик, платформа, контрольная точка и ошибка скрипта (Л.7): видно,
        // почему дверь не открылась.
        let mut q = self
            .world
            .query::<(&super::signals::Timer, &GlobalPlacement, Option<&Name>)>();
        for (t, g, name) in q.iter(&self.world) {
            let who = name.map_or("таймер", Name::as_str);
            labels.push((center(g), format!("{who}: через {:.1} с", t.left.max(0.0))));
        }
        let mut q = self
            .world
            .query::<(&super::signals::Counter, &GlobalPlacement, Option<&Name>)>();
        for (c, g, name) in q.iter(&self.world) {
            let who = name.map_or("счётчик", Name::as_str);
            let state = if c.count >= c.need {
                ", открыт"
            } else {
                ""
            };
            labels.push((
                center(g),
                format!("{who}: {} из {}{state}", c.count, c.need),
            ));
        }
        let mut q = self
            .world
            .query::<(&super::signals::Mover, &GlobalPlacement, Option<&Name>)>();
        for (m, g, name) in q.iter(&self.world) {
            let who = name.map_or("платформа", Name::as_str);
            let state = if m.run { "едет" } else { "стоит" };
            labels.push((center(g), format!("{who}: {state}")));
        }
        // Материалы (Тв.6): что за материал и его числа; источники — рамкой.
        let mut q = self.world.query::<(
            &super::matter::Matter,
            &GlobalPlacement,
            &TouchArea,
            Option<&Name>,
        )>();
        for (m, g, t, name) in q.iter(&self.world) {
            if g.hidden {
                continue;
            }
            let who = name.map_or("предмет", Name::as_str);
            rect(
                &mut lines.lines,
                super::props::area_in(g, t.0, t.1),
                DebugKind::Sensor,
            );
            labels.push((center(g), format!("{who}: {}", m.describe())));
        }
        let mut q = self.world.query::<(
            &super::matter::Emitter,
            &GlobalPlacement,
            &TouchArea,
            Option<&Name>,
        )>();
        for (s, g, t, name) in q.iter(&self.world) {
            if g.hidden {
                continue;
            }
            let who = name.map_or("источник", Name::as_str);
            rect(
                &mut lines.lines,
                super::props::area_in(g, t.0, s.half),
                DebugKind::Sensor,
            );
            let what = match s.what {
                reyvec_data::materials::Effect::Fire => "огонь",
                reyvec_data::materials::Effect::Water => "вода",
                reyvec_data::materials::Effect::Cold => "холод",
                reyvec_data::materials::Effect::Power => "ток",
            };
            let on = if s.run {
                "включён"
            } else {
                "выключен"
            };
            labels.push((center(g), format!("{who}: {what}, {on}")));
        }
        let now = self.world.resource::<SceneTime>().0;
        let mut q = self
            .world
            .query::<(&super::director::Director, &GlobalPlacement, Option<&Name>)>();
        for (d, g, name) in q.iter(&self.world) {
            let who = name.map_or("режиссёр", Name::as_str);
            labels.push((center(g), format!("{who}: {}", d.describe(now))));
        }
        let mut q = self
            .world
            .query::<(&super::signals::Checkpoint, &GlobalPlacement, Option<&Name>)>();
        for (c, g, name) in q.iter(&self.world) {
            if c.current {
                let who = name.map_or("точка", Name::as_str);
                labels.push((center(g), format!("{who}: текущая")));
            }
        }
        let errors: Vec<([f32; 2], String)> = {
            let mut q = self
                .world
                .query::<(&Scripted, &GlobalPlacement, Option<&Name>)>();
            let scripts = &self.world.resource::<ScriptRes>().scripts;
            q.iter(&self.world)
                .filter_map(|(s, g, name)| {
                    let e = s.actors.iter().find_map(|a| scripts.error_of(a))?;
                    let who = name.map_or("скрипт", Name::as_str);
                    Some((center(g), format!("{who}: ошибка скрипта — {e}")))
                })
                .collect()
        };
        labels.extend(errors);

        // Провода: от предмета к каждой цели; сработавший недавно — светится.
        let step = self.world.resource::<Events>().step;
        let recent: Vec<(Entity, Signal)> = self
            .world
            .resource::<Logic>()
            .recent
            .iter()
            .filter(|(s, ..)| s + WIRE_FLASH_STEPS >= step)
            .map(|&(_, e, sig)| (e, sig))
            .collect();
        let mut q = self.world.query::<(Entity, &Sender, &GlobalPlacement)>();
        let senders: Vec<_> = q
            .iter(&self.world)
            .map(|(e, s, g)| (e, s.wires.clone(), s.targets.clone(), center(g)))
            .collect();
        for (e, wires, targets, from) in senders {
            for (w, targets) in wires.iter().zip(&targets) {
                let live = recent.contains(&(e, w.on));
                for &t in targets {
                    let Some(g) = self.world.get::<GlobalPlacement>(t) else {
                        continue;
                    };
                    lines.lines.push(Line2 {
                        a: from,
                        b: center(g),
                        kind: if live {
                            DebugKind::WireLive
                        } else {
                            DebugKind::Wire
                        },
                    });
                }
            }
        }
        let signals = self.signal_notes();
        let nodes = self.node_notes(step);
        SceneDebug {
            lines,
            labels,
            step,
            signals,
            nodes,
        }
    }

    /// След узлов (Ил.3): скрипты узлов сообщают, какие узлы сработали. Включается
    /// вместе с отладочным показом; переключение пересобирает файлы `.rlogic`.
    pub fn set_node_trace(&mut self, on: bool) {
        let mut res = self.world.resource_mut::<ScriptRes>();
        if res.scripts.node_trace() != on {
            res.scripts.set_node_trace(on);
            res.node_log.clear();
        }
    }

    /// Свежие срабатывания узлов — в общий список с шагом `step`; весь список.
    fn node_notes(&mut self, step: u64) -> Vec<(u64, reyvec_script::NodeHit)> {
        let mut res = self.world.resource_mut::<ScriptRes>();
        let fresh = res.scripts.take_node_hits();
        res.node_log.extend(fresh.into_iter().map(|h| (step, h)));
        let extra = res.node_log.len().saturating_sub(NODE_LOG);
        res.node_log.drain(..extra);
        res.node_log.iter().cloned().collect()
    }

    /// Журнал игры (ЛК.7): последние сигналы с проводами, которые их слушают.
    pub fn signal_notes(&mut self) -> Vec<SignalNote> {
        let recent: Vec<(u64, Entity, Signal)> = self
            .world
            .resource::<Logic>()
            .recent
            .iter()
            .copied()
            .collect();
        recent
            .into_iter()
            .map(|(step, e, signal)| {
                let who = self
                    .world
                    .get::<Name>(e)
                    .map_or(String::new(), |n| n.as_str().to_owned());
                let wires = self.world.get::<Sender>(e).map_or(Vec::new(), |s| {
                    s.wires
                        .iter()
                        .filter(|w| w.on == signal)
                        .map(|w| {
                            let to = match (&w.to, &w.tag) {
                                (Some(to), _) => to.clone(),
                                (None, Some(tag)) => format!("#{tag}"),
                                (None, None) => String::new(),
                            };
                            (to, w.action)
                        })
                        .collect()
                });
                SignalNote {
                    step,
                    who,
                    signal,
                    wires,
                }
            })
            .collect()
    }
}
