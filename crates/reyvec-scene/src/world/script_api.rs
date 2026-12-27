//! Скрипты и мир сцены (9.10): вид сцены для `scene.*` перед шагом скриптов и их
//! команды после него.
//!
//! Предметы попадают в вид один раз, при первом шаге (имя, метки, свойства, есть ли
//! дверь, тело, скрипт); на каждом шаге обновляются только места и «спрятан ли». Сцена
//! без скриптов ничего не платит: вид не строится.

use super::*;
use crate::PropScript as _;
use reyvec_script::{SceneCommand, ViewItem};

use super::signals::apply;
use crate::{Prop, WireAction};

/// Вид построен (предметы положены).
#[derive(Resource, Default)]
pub(super) struct ViewBuilt(bool);

/// Чей номер поверхности мира столкновений (для `scene.ray`): номер и имя предмета.
#[derive(Resource, Default, Clone)]
pub(super) struct RayNames(std::sync::Arc<std::collections::HashMap<u64, (u64, String)>>);

/// Ближайший предок с именем (сама сущность, если у неё есть имя).
fn named_owner(world: &World, mut e: Entity) -> Option<(Entity, String)> {
    for _ in 0..64 {
        if let Some(n) = world.get::<Name>(e) {
            return Some((e, n.as_str().to_owned()));
        }
        e = world.get::<ChildOf>(e)?.parent();
    }
    None
}

/// Луч скриптам на этот шаг: снимок мира столкновений (уровень и тела).
fn ray_fn(world: &World) -> reyvec_script::RayFn {
    let mut space = Space::default();
    space.extend(world.resource::<Solids>().2.iter().cloned());
    space.extend(world.resource::<PhysicsRes>().surfaces.iter().cloned());
    let names = world.resource::<RayNames>().0.clone();
    Box::new(move |at, dir, max| {
        let (dist, hit) = space.ray(at, dir, max)?;
        let len = dir[0].hypot(dir[1]);
        Some(reyvec_script::RayHit {
            at: [at[0] + dir[0] / len * dist, at[1] + dir[1] / len * dist],
            normal: hit.normal,
            dist,
            item: names.get(&hit.id).cloned(),
        })
    })
}

type ViewQuery<'a> = (
    Entity,
    &'a Name,
    &'a GlobalPlacement,
    Option<&'a Props>,
    Has<Door>,
    Has<Mover>,
    Has<PhysBody>,
    Has<Scripted>,
);

/// Перед шагом скриптов: предметы и их места в вид `scene`.
pub(super) fn script_view(world: &mut World) {
    let mut scripted = world.query::<&Scripted>();
    if scripted.iter(world).next().is_none() {
        return;
    }
    let built = world.get_resource::<ViewBuilt>().is_some_and(|b| b.0);
    let mut q = world.query::<ViewQuery>();
    let view = world.resource::<ScriptRes>().scripts.view().clone();
    let mut view = view.lock().unwrap_or_else(|e| e.into_inner());
    let at = |g: &GlobalPlacement| {
        let c = g.affine.translation();
        [c.x, c.y]
    };
    if built {
        for (e, _, g, _, _, _, _, _) in q.iter(world) {
            if let Some(it) = view.item_mut(e.to_bits()) {
                it.at = at(g);
                it.hidden = g.hidden;
            }
        }
        view.ray = Some(ray_fn(world));
        view.light = Some(super::lit::light_fn(world));
        return;
    }
    let mut items: Vec<(u32, ViewItem)> = q
        .iter(world)
        .map(|(e, name, g, props, door, rides, body, scripted)| {
            let order = props.map_or(u32::MAX, |p| p.order);
            (
                order,
                ViewItem {
                    id: e.to_bits(),
                    name: name.as_str().to_owned(),
                    tags: props.map(|p| p.tags.clone()).unwrap_or_default(),
                    props: props
                        .map(|p| {
                            p.values
                                .iter()
                                .map(|(k, v)| (k.clone(), v.script()))
                                .collect()
                        })
                        .unwrap_or_default(),
                    at: at(g),
                    door,
                    rides,
                    body,
                    scripted,
                    hidden: g.hidden,
                    z: 0.0,
                },
            )
        })
        .collect();
    // По порядку в файле (метки — как у сигналов), без свойств — в конце.
    items.sort_by_key(|(o, it)| (*o, it.id));
    view.set_items(items.into_iter().map(|(_, it)| it).collect());
    view.spawners = world.resource::<PhysicsRes>().extra.spawners();
    view.cues = crate::Cue::NAMES.iter().map(|(n, _)| *n).collect();
    view.sound_files = reyvec_frame::SOUND_EXTENSIONS;
    // Чьи поверхности: твёрдое уровня — по предку с именем, тела — по номеру тела.
    let mut names = std::collections::HashMap::new();
    let mut solids = world.query_filtered::<Entity, With<Solid>>();
    for e in solids.iter(world) {
        if let Some((owner, name)) = named_owner(world, e) {
            names.insert(e.to_bits(), (owner.to_bits(), name));
        }
    }
    let bodies = world.resource::<PhysicsRes>().bodies.clone();
    let mut q = world.query::<(Entity, &Name, &PhysBody)>();
    for (e, n, b) in q.iter(world) {
        if let Some(i) = bodies.iter().position(|id| *id == b.id) {
            names.insert(
                PLATFORM_IDS + i as u64,
                (e.to_bits(), n.as_str().to_owned()),
            );
        }
    }
    world.insert_resource(RayNames(std::sync::Arc::new(names)));
    view.ray = Some(ray_fn(world));
    view.light = Some(super::lit::light_fn(world));
    drop(view);
    world.insert_resource(ViewBuilt(true));
}

/// После шага скриптов: их команды `scene.*`.
pub(super) fn script_commands(world: &mut World) {
    let commands = {
        let res = world.resource::<ScriptRes>();
        let mut view = res.scripts.view().lock().unwrap_or_else(|e| e.into_inner());
        view.take_commands()
    };
    for c in commands {
        command(world, c);
    }
}

fn entity(world: &World, id: u64) -> Option<Entity> {
    let e = Entity::try_from_bits(id)?;
    world.get_entity(e).ok().map(|_| e)
}

fn command(world: &mut World, c: SceneCommand) {
    match c {
        SceneCommand::Set { id, key, value } => {
            let Some(e) = entity(world, id) else { return };
            set_prop(world, e, &key, value.as_ref().map(Prop::from_script));
        }
        SceneCommand::Door { id, open } => {
            if let Some(e) = entity(world, id) {
                let a = match open {
                    Some(true) => WireAction::Open,
                    Some(false) => WireAction::Close,
                    None => WireAction::Toggle,
                };
                apply(world, e, a);
            }
        }
        SceneCommand::Ride { id, run } => {
            if let Some(e) = entity(world, id) {
                let a = if run {
                    WireAction::Start
                } else {
                    WireAction::Stop
                };
                apply(world, e, a);
            }
        }
        SceneCommand::Show { id, shown } => {
            if let Some(e) = entity(world, id) {
                let a = if shown {
                    WireAction::Show
                } else {
                    WireAction::Hide
                };
                apply(world, e, a);
            }
        }
        SceneCommand::Push { id, vel } => {
            let Some(b) = entity(world, id).and_then(|e| world.get::<PhysBody>(e).copied()) else {
                return;
            };
            world
                .resource_mut::<PhysicsRes>()
                .physics
                .kick(b.id, [vel[0], vel[1]], 0.0);
        }
        SceneCommand::Spawn { name, at, vel } => {
            world
                .resource_mut::<PhysicsRes>()
                .extra
                .request(&name, at, vel);
        }
        SceneCommand::Shoot { at, vel, damage } => {
            world.resource_mut::<shots::Shots>().add(at, vel, damage);
        }
        // Образцы объёма (С.6г) листу не приходят: его скрипты шлют `Spawn`.
        SceneCommand::Spawn3 { .. } => {}
        // Камеры уровня (Кам.1) пока только у сцен 3D; у листа своя камера с зонами.
        SceneCommand::Camera { .. } => {}
        SceneCommand::Cue {
            cue,
            at,
            power,
            dir,
            sound,
            burst,
        } => {
            let Some(cue) = crate::Cue::named(&cue) else {
                // Не отклик — файл звука (Зв.1): событие несёт его номер в списке.
                if sound && reyvec_frame::is_sound_file(&cue) {
                    let file = world.resource_mut::<SoundFiles>().index(&cue);
                    let mut events = world.resource_mut::<Events>();
                    let step = events.step;
                    events.list.push_back((
                        step,
                        GameEvent::Sound {
                            at: [at[0] as f32, at[1] as f32],
                            file,
                            power: power as f32,
                        },
                    ));
                }
                return;
            };
            let mut events = world.resource_mut::<Events>();
            let step = events.step;
            events.list.push_back((
                step,
                GameEvent::Cue {
                    at: [at[0] as f32, at[1] as f32],
                    cue,
                    power: power as f32,
                    dir: dir as f32,
                    sound,
                    burst,
                },
            ));
        }
        SceneCommand::Dig { at, r, matter } => {
            use reyvec_terrain::Matter;
            let m = match matter.as_deref() {
                None => Matter::Empty,
                Some("stone") => Matter::Stone,
                Some("sand") => Matter::Sand,
                Some(_) => Matter::Earth,
            };
            world
                .resource_mut::<super::earth::EarthRes>()
                .requests
                .push(([at[0] as f32, at[1] as f32], r as f32, m));
        }
        // Четыре числа в 2D: z не нужен, круг по (x, y).
        SceneCommand::Dig3 { at, r, fill } => {
            let m = if fill {
                reyvec_terrain::Matter::Earth
            } else {
                reyvec_terrain::Matter::Empty
            };
            world
                .resource_mut::<super::earth::EarthRes>()
                .requests
                .push(([at[0] as f32, at[1] as f32], r as f32, m));
        }
        // Следы на предметах (Мт.8/9) — только в 3D.
        SceneCommand::Mark { .. } => {
            tracing::warn!("Скрипт: scene.hole и scene.stain работают только в сцене 3D");
        }
        SceneCommand::Travel { level, point } => {
            let mut wish = world.resource_mut::<signals::TravelWish>();
            if wish.0.is_none() {
                tracing::info!("Скрипт: на уровень «{level}», к «{point}»");
                wish.0 = Some(Arc::new(reyvec_frame::Travel {
                    level,
                    point,
                    finish: false,
                }));
            }
        }
        SceneCommand::Music { file } => {
            let dir = world.resource::<SoundFiles>().dir.clone();
            let path = file.and_then(|f| super::music_path(dir.as_deref(), &f));
            world.resource_mut::<Music>().0 = path;
        }
        SceneCommand::Acoustics {
            like,
            echo,
            room,
            time,
            muffle,
        } => {
            let mut level = world.resource_mut::<LevelAcoustics>();
            let any = like.is_some() || [echo, room, time, muffle].iter().any(Option::is_some);
            if !any {
                level.script = None;
                return;
            }
            let fields = reyvec_frame::AcousticsFields {
                like,
                echo: echo.map(|v| v as f32),
                room: room.map(|v| v as f32),
                time: time.map(|v| v as f32),
                muffle: muffle.map(|v| v as f32),
            };
            match reyvec_frame::AcousticsDesc::Custom(fields).resolve() {
                Ok(a) => level.script = Some(a),
                Err(e) => tracing::warn!("Скрипт: scene.acoustics: {e}"),
            }
        }
        SceneCommand::Menu => {
            let mut wish = world.resource_mut::<signals::MenuWish>();
            wish.0 = wish.0.wrapping_add(1);
        }
        SceneCommand::Shake { power, time } => {
            let mut c = world.resource_mut::<Combat>();
            if time > 0.0 && power > 0.0 {
                c.shake = power;
                c.shake_time = time;
                c.shake_left = time;
            }
        }
        SceneCommand::Signal { id, name, from } => {
            if let Some(e) = entity(world, id)
                && world.get::<Scripted>(e).is_some()
            {
                world
                    .resource_mut::<Logic>()
                    .to_scripts
                    .push((e, name, from));
            }
        }
    }
}

/// Свойство на ходу: в `Props`, а встроенные — туда, где они действуют.
pub(super) fn set_prop(world: &mut World, e: Entity, key: &str, value: Option<Prop>) {
    {
        let mut ent = world.entity_mut(e);
        if ent.get::<Props>().is_none() {
            ent.insert(Props::default());
        }
        let Some(mut p) = ent.get_mut::<Props>() else {
            return;
        };
        match value.clone() {
            Some(v) => {
                p.values.insert(key.to_owned(), v);
            }
            None => {
                p.values.remove(key);
            }
        }
    }
    match key {
        "damage" | "burns" => {
            let props = world
                .get::<Props>(e)
                .map(|p| p.values.clone())
                .unwrap_or_default();
            let area = world.get::<TouchArea>(e).copied();
            let mut ent = world.entity_mut(e);
            match area.and_then(|a| Hazard::from_props(&props, a.0, a.1)) {
                Some(h) => {
                    ent.insert((h, Dynamic));
                }
                None => {
                    ent.remove::<Hazard>();
                    if let Some(mut place) = ent.get_mut::<Placement>() {
                        place.flash = 0.0;
                    }
                }
            }
        }
        "hidden" => {
            let hide = value.as_ref().and_then(Prop::flag) == Some(true);
            let a = if hide {
                WireAction::Hide
            } else {
                WireAction::Show
            };
            apply(world, e, a);
        }
        "grab" => {
            if let Some(b) = world.get::<PhysBody>(e).copied() {
                let can = value.as_ref().and_then(Prop::flag) != Some(false);
                world
                    .resource_mut::<PhysicsRes>()
                    .physics
                    .set_grab(b.id, can);
            }
        }
        _ => {}
    }
}
