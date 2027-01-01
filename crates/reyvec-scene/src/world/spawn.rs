//! Сборка мира из файла сцены: предмет за предметом, с фигурами, светом, телами и скриптами.

use super::*;

pub(super) struct Spawner<'a> {
    pub(super) world: &'a mut World,
    pub(super) library: &'a mut ShapeLibrary,
    pub(super) cache: &'a mut ShapeCache,
    pub(super) dir: Option<&'a std::path::Path>,
    pub(super) order: u32,
    pub(super) entities: usize,
    /// Есть предмет со скриптом: после всех предметов нужны единичные фигуры (снаряды,
    /// Дм.3) — в том же порядке, что и в `SceneFile::prepare`.
    pub(super) scripted: bool,
    /// Строится содержимое героя: внутри него бывают кости его поз.
    pub(super) in_player: bool,
    pub(super) rig: Option<Arc<reyvec_game::Rig>>,
    /// Строящийся герой (хозяин костей) и сколько героев уже есть.
    pub(super) hero: Option<Entity>,
    pub(super) heroes: usize,
    /// Слои столкновений сцены (9.6а) и слой строящегося предмета (вложенные
    /// наследуют слой родителя).
    pub(super) layers: crate::Layers,
    pub(super) layer: Option<String>,
    /// Сколько зон уже собрано (номер следующей).
    pub(super) zones: u32,
}

impl Spawner<'_> {
    /// Рисунок SVG: готовый из кэша или прочитанный и нарезанный здесь же.
    pub(super) fn picture(&mut self, p: &crate::PictureDesc) -> Result<Arc<SvgDrawing>, String> {
        let file = assets::picture_file(self.dir, p)?;
        self.cache.mark_used(&file.key);
        if let Some(d) = self.cache.svgs.get(&file.key) {
            return Ok(d.clone());
        }
        let d = Arc::new(assets::load_picture(&file, p.height, self.library)?);
        self.cache.svgs.insert(file.key, d.clone());
        Ok(d)
    }

    pub(super) fn motif(
        &mut self,
        m: &crate::MorphDesc,
    ) -> Result<Arc<reyvec_motif::MorphFile>, String> {
        let file = assets::motif_file(self.dir, m)?;
        self.cache.mark_used(&file.key);
        if let Some(f) = self.cache.motifs.get(&file.key) {
            return Ok(f.clone());
        }
        let f = Arc::new(assets::load_motif(&file, self.library)?);
        self.cache.motifs.insert(file.key, f.clone());
        Ok(f)
    }

    /// Позы героя (9.13а): свой файл рядом со сценой или встроенные.
    fn rig(&self, p: &crate::PlayerDesc) -> Result<Arc<reyvec_game::Rig>, String> {
        let Some(file) = &p.anim else {
            return Ok(reyvec_game::Rig::hero());
        };
        let path = reyvec_files::path_of(self.dir, file);
        let text = std::fs::read_to_string(&path)
            .map_err(|e| format!("позы «{file}»: не прочитать {} ({e})", path.display()))?;
        reyvec_game::Rig::parse(&text)
            .map(Arc::new)
            .map_err(|m| format!("позы «{file}», {m}"))
    }

    /// Персонаж из листов кадров (Дм.1в): из кэша или прочитанный здесь же.
    fn sprite(&mut self, file: &str) -> Result<Arc<crate::sprite::SpriteSet>, String> {
        let found = assets::AssetFile::find(self.dir, file, "sprite", "")
            .map_err(|m| format!("персонаж «{file}»: {m}"))?;
        self.cache.mark_used(&found.key);
        if let Some(s) = self.cache.sprite(&found.key) {
            return Ok(s);
        }
        let set = Arc::new(
            crate::sprite::SpriteSet::load(&found.path)
                .map_err(|m| format!("персонаж «{file}»: {m}"))?,
        );
        self.cache.keep_sprite(found.key, set.clone());
        Ok(set)
    }

    /// Слой и маска строящегося предмета; без своего слоя — `default`.
    pub(super) fn layer_of(&self, default: u32) -> (u32, u32) {
        self.layers.of_node(self.layer.as_deref(), default)
    }

    pub(super) fn next(&mut self) -> u32 {
        self.order += 1;
        self.order
    }

    /// Кукла врага (9.6г): части из его фигур и их невидимые копии без родителя.
    fn ragdoll(&mut self, n: &NodeDesc, name: &str) -> Result<Ragdoll, SceneError> {
        let (parts, torso) = ragdoll::parts_of(&n.shapes, n.scale);
        let mut entities = Vec::with_capacity(parts.len());
        for (j, shape) in n.shapes.iter().enumerate() {
            let id = shape.shape_id(self.library, self.cache).map_err(|m| {
                SceneError::new(format!("предмет «{name}», кукла, фигура {}: {m}", j + 1))
            })?;
            let color = shape.placement().2;
            let order = self.next();
            entities.push(self.spawn(
                (
                    Name::new(format!("{name}: кукла {}", j + 1)),
                    Placement {
                        depth: n.depth,
                        shadow: n.shadow,
                        opacity: 0.0,
                        ..Placement::IDENTITY
                    },
                    GlobalPlacement::ROOT,
                    VectorShape {
                        id,
                        tint: color.0,
                        order,
                        morph: None,
                    },
                    Dynamic,
                ),
                None,
            ));
        }
        Ok(Ragdoll {
            parts,
            entities,
            scale: n.scale,
            torso,
        })
    }

    /// Запас обломков (6.10): квадраты, которые ждут, пока кого-нибудь разобьют.
    /// Создаётся один раз, при первом манекене.
    pub(super) fn debris_pool(&mut self) -> Result<(), SceneError> {
        if !self.world.resource::<PhysicsRes>().pieces.is_empty() {
            return Ok(());
        }
        let id = crate::debris_square()
            .shape_id(self.library, self.cache)
            .map_err(|m| SceneError::new(format!("обломки: {m}")))?;
        let mut pieces = Vec::with_capacity(PIECES);
        for _ in 0..PIECES {
            let order = self.next();
            let entity = self.spawn(
                (
                    Name::new("обломок"),
                    Placement {
                        depth: 2.5,
                        opacity: 0.0,
                        shadow: Some(false),
                        ..Placement::IDENTITY
                    },
                    GlobalPlacement::ROOT,
                    VectorShape {
                        id,
                        tint: Color::WHITE,
                        order,
                        morph: None,
                    },
                    Dynamic,
                ),
                None,
            );
            pieces.push(Piece {
                entity,
                body: None,
                left: 0.0,
            });
        }
        self.world.resource_mut::<PhysicsRes>().pieces = pieces;
        Ok(())
    }

    pub(super) fn spawn(&mut self, bundle: impl Bundle, parent: Option<Entity>) -> Entity {
        let id = super::save::SaveId(self.entities as u32);
        self.entities += 1;
        let mut e = self.world.spawn((bundle, id));
        if let Some(p) = parent {
            e.insert(ChildOf(p));
        }
        e.id()
    }

    /// Отрезок 1×1, круг диаметром 1 и треугольник для мягких тел, ниток сочленений и воды.
    pub(super) fn units(&mut self) -> Result<(), SceneError> {
        if self
            .world
            .resource::<PhysicsRes>()
            .extra
            .unit_rect
            .is_some()
        {
            return Ok(());
        }
        let fail = |m: String| SceneError::new(format!("нитки физики: {m}"));
        let [rect, circle, tri] = crate::unit_shapes();
        let rect = rect.shape_id(self.library, self.cache).map_err(fail)?;
        let circle = circle.shape_id(self.library, self.cache).map_err(fail)?;
        let tri = tri.shape_id(self.library, self.cache).map_err(fail)?;
        let mut res = self.world.resource_mut::<PhysicsRes>();
        res.extra.unit_rect = Some(rect);
        res.extra.unit_circle = Some(circle);
        res.extra.unit_tri = Some(tri);
        Ok(())
    }

    /// Предмет из файла: с повтором — несколько копий, с выбросом — запас невидимых
    /// копий, которые по очереди становятся новыми телами.
    pub(super) fn node(
        &mut self,
        n: &NodeDesc,
        parent: Option<Entity>,
        path: &str,
    ) -> Result<(), SceneError> {
        let name = if n.name.is_empty() {
            path.to_string()
        } else {
            n.name.clone()
        };
        if n.repeat.is_some() {
            for copy in phys::repeat_copies(n, &name) {
                self.node_one(&copy, parent, path)?;
            }
            return Ok(());
        }
        if let Some(spawn) = n.spawn {
            let mut slots = Vec::with_capacity(spawn.max);
            for k in 0..spawn.max {
                let copy = NodeDesc {
                    name: format!("{name} ~{}", k + 1),
                    body: None,
                    spawn: None,
                    opacity: 0.0,
                    ..n.clone()
                };
                let e = self.node_one(&copy, parent, path)?;
                self.world.entity_mut(e).insert((SpawnSlot, Dynamic));
                slots.push(e);
            }
            let layer = self.layers.of_node(
                n.layer.as_deref().or(self.layer.as_deref()),
                reyvec_game::layer::BODY,
            );
            self.world
                .resource_mut::<PhysicsRes>()
                .extra
                .add_emitter(n, spawn, slots, layer);
            return Ok(());
        }
        self.node_one(n, parent, path).map(|_| ())
    }

    pub(super) fn node_one(
        &mut self,
        n: &NodeDesc,
        parent: Option<Entity>,
        path: &str,
    ) -> Result<Entity, SceneError> {
        let placement = Placement {
            at: [n.at.0, n.at.1],
            depth: n.depth,
            angle: n.angle,
            scale: n.scale,
            shadow: n.shadow,
            opacity: n.opacity,
            flip: false,
            flash: 0.0,
        };
        let outer_layer = self.layer.clone();
        if n.layer.is_some() {
            self.layer = n.layer.clone();
        }
        let name = if n.name.is_empty() {
            path.to_string()
        } else {
            n.name.clone()
        };
        let me = self.spawn(
            (Name::new(name.clone()), placement, GlobalPlacement::ROOT),
            parent,
        );
        if let Some(id) = n.id {
            self.world.entity_mut(me).insert(super::save::FileId(id));
        }
        if !n.props.is_empty() || !n.tags.is_empty() {
            let order = self.next();
            self.world.entity_mut(me).insert(Props {
                values: n.props.clone(),
                tags: n.tags.clone(),
                order,
            });
        }
        let (center, half) = super::props::touch_box(n);
        self.world.entity_mut(me).insert(TouchArea(center, half));
        if let Some(text) = &n.hint {
            self.world
                .entity_mut(me)
                .insert(super::signals::Hint(text.clone()));
        }
        if let Some(b) = n.block {
            if n.solids.is_empty() && n.tiles.is_none() {
                return Err(SceneError::new(format!(
                    "{name}: block — ящику нужно твёрдое (solids), иначе его не толкнуть"
                )));
            }
            if !(b.step >= 0.0 && b.time > 0.0 && b.push >= 0.0) {
                return Err(SceneError::new(format!(
                    "{name}: block — step не меньше 0, time больше 0, push не меньше 0"
                )));
            }
            self.world
                .entity_mut(me)
                .insert((super::blocks::Block::of(b), Dynamic));
        }
        // Станция (Жн.9) — «Место» «отдохнуть».
        let station_spot = n.station.as_ref().map(|st| crate::SpotDesc {
            name: format!("«{}»", st.name.trim()),
            verb: "отдохнуть у станции".to_owned(),
            look: "Здоровье полное, игра сохранена. С карты (пауза) — быстрый переход".to_owned(),
            ..crate::SpotDesc::default()
        });
        if let Some(st) = &n.station {
            if n.spot.is_some() {
                return Err(SceneError::new(format!(
                    "{name}: station — уже «Место» само, spot у станции не нужен"
                )));
            }
            if st.name.trim().is_empty() {
                return Err(SceneError::new(format!(
                    "{name}: station — нужно имя: station: (name: \"У входа\")"
                )));
            }
            self.world.entity_mut(me).insert(super::signals::Station {
                name: st.name.trim().to_owned(),
            });
        }
        // Станция варки (Иг.4) — «Место» «варить».
        let craft_spot = n.craft.as_ref().map(|c| crate::SpotDesc {
            name: if n.name.trim().is_empty() {
                c.station.trim().to_owned()
            } else {
                n.name.clone()
            },
            verb: "варить:".to_owned(),
            ..crate::SpotDesc::default()
        });
        if let Some(c) = &n.craft {
            if n.spot.is_some() || n.station.is_some() {
                return Err(SceneError::new(format!(
                    "{name}: craft — уже «Место» само, spot и station рядом не нужны"
                )));
            }
            if c.station.trim().is_empty() {
                return Err(SceneError::new(format!(
                    "{name}: craft — нужно имя станции, как в столбце stanciya рецептов: craft: (station: \"печь\")"
                )));
            }
            self.world.entity_mut(me).insert(super::craft::Workbench {
                station: c.station.trim().to_owned(),
                busy: None,
            });
        }
        if let Some(s) = n
            .spot
            .as_ref()
            .or(station_spot.as_ref())
            .or(craft_spot.as_ref())
        {
            let spot = super::signals::Spot::of(s, n, center, half);
            if s.turn != 0.0 {
                self.world.entity_mut(me).insert(Dynamic);
            }
            self.world
                .entity_mut(me)
                .insert((super::signals::Hint(spot.prompt()), spot));
        }
        if let Some(dialog) = &n.talk {
            self.world
                .entity_mut(me)
                .insert(super::signals::Talker(dialog.clone()));
        }
        if let Some(who) = &n.speak {
            self.world
                .entity_mut(me)
                .insert(super::speak::Speaker(who.clone()));
        }
        if let Some(h) = Hazard::of(n) {
            self.world.entity_mut(me).insert((h, Dynamic));
        }
        if let Some(b) = n.button {
            self.world.entity_mut(me).insert((
                Button {
                    half: [b.size.0 * 0.5, b.size.1 * 0.5],
                    mode: b.mode,
                    pressed: false,
                    base: placement,
                },
                Dynamic,
            ));
        }
        if let Some(d) = n.door {
            let door = Door {
                by: [d.by.0, d.by.1],
                time: d.time,
                open: if d.open { 1.0 } else { 0.0 },
                want: d.open,
                base: placement.at,
            };
            let mut e = self.world.entity_mut(me);
            if let Some(mut p) = e.get_mut::<Placement>() {
                p.at = door.place();
            }
            e.insert((door, Dynamic));
            if d.needs_key {
                let (center, half) = super::props::touch_box(n);
                e.insert(super::details::Lock { center, half });
            }
        }
        let used = n.spot.iter().flat_map(|s| s.uses.iter().map(|u| &u.item));
        for id in n.item.iter().chain(used) {
            let items = self.world.resource::<super::live::Items>();
            if !items.0.contains_key(id) {
                let mut known: Vec<&str> = items.0.keys().map(String::as_str).collect();
                known.truncate(12);
                return Err(SceneError::new(if known.is_empty() {
                    format!("{name}: item «{id}» — в проекте нет таблицы «Данных» predmety (Жн.2)")
                } else {
                    format!(
                        "{name}: item «{id}» — нет такой строки в таблице predmety; есть {}",
                        known.join(", ")
                    )
                }));
            }
        }
        if let Some(cond) = &n.barrier {
            let mut c = reyvec_story::cond::Conditions::new();
            c.compile(cond)
                .map_err(|e| SceneError::new(format!("{name}: barrier «{cond}»: {e}")))?;
            self.world.entity_mut(me).insert((
                super::details::Barrier {
                    cond: std::sync::Arc::from(cond.as_str()),
                    warned: false,
                },
                Dynamic,
            ));
            self.world
                .get_resource_or_insert_with(super::details::BarrierCheck::default);
        }
        if n.key || n.coin || n.heal > 0 || n.remember.is_some() || n.item.is_some() {
            let (center, half) = super::props::touch_box(n);
            let (coin, heal) = (n.coin, n.heal);
            let remember = n.remember.as_deref().map(std::sync::Arc::from);
            let item = n.item.as_deref().map(std::sync::Arc::from);
            let by_hand = n.spot.is_some();
            self.world.entity_mut(me).insert((
                super::details::KeyItem {
                    center,
                    half,
                    coin,
                    heal,
                    remember,
                    item,
                    by_hand,
                },
                Dynamic,
            ));
        }
        // Значок предмета (Жн.2): у предмета без фигур — картинка из столбца `znachok`.
        if let Some(id) = &n.item
            && n.shapes.is_empty()
        {
            let icon = self
                .world
                .resource::<super::live::Items>()
                .0
                .get(id)
                .map(|i| i.icon.clone())
                .unwrap_or_default();
            if !icon.is_empty() {
                let (_, half) = super::props::touch_box(n);
                let mut images = self.world.resource_mut::<sprites::Images>();
                match sprites::ItemPicture::load(&mut images, &icon, half[1] * 2.0) {
                    Ok(p) => {
                        self.world.entity_mut(me).insert(p);
                    }
                    Err(m) => tracing::warn!("{name}: значок «{id}»: {m}"),
                }
            }
        }
        if let Some(height) = n.spring {
            let (center, half) = super::props::touch_box(n);
            self.world.entity_mut(me).insert(super::details::Spring {
                center,
                half,
                height,
            });
        }
        if let Some(c) = n.crumble {
            self.world
                .entity_mut(me)
                .insert((super::details::Crumble::new(c, placement.at), Dynamic));
        }
        if let Some(d) = &n.path {
            let m = Mover::of(d, placement.at);
            let mut e = self.world.entity_mut(me);
            if let Some(mut p) = e.get_mut::<Placement>() {
                p.at = m.pos;
            }
            e.insert((m, Dynamic));
        }
        if let Some(p) = n.pump {
            self.world.entity_mut(me).insert(super::water::Pump {
                from: p.from.map(|(x, y)| [x, y]),
                to: p.to.map(|(x, y)| [x, y]),
                rate: p.rate.max(0.0),
                run: p.run,
            });
        }
        if let Some(d) = n.sensor {
            self.world.entity_mut(me).insert(super::water::Sensor {
                half: [d.size.0 * 0.5, d.size.1 * 0.5],
                full: d.full.clamp(0.0, 1.0),
                wet: false,
                changed: None,
            });
        }
        if let Some(id) = &n.material {
            let mats = self.world.resource::<super::matter::Materials>();
            let Some(mat) = mats.get(id).cloned() else {
                let all: Vec<&str> = mats.0.iter().map(|m| m.id.as_str()).collect();
                return Err(SceneError::new(format!(
                    "{name}: material «{id}» — такого нет в таблице materialy; есть: {}",
                    all.join(", ")
                )));
            };
            self.world
                .entity_mut(me)
                .insert((super::matter::Matter::new(mat), Dynamic));
        }
        if let Some(d) = n.emit {
            if !(d.size.0 > 0.0 && d.size.1 > 0.0) {
                return Err(SceneError::new(format!(
                    "{name}: emit — size больше 0 по обеим сторонам"
                )));
            }
            self.world.entity_mut(me).insert(super::matter::Emitter {
                what: d.what,
                half: [d.size.0 * 0.5, d.size.1 * 0.5],
                run: d.run,
                start: d.run,
            });
        }
        if let Some(d) = &n.director {
            let (a, b) = d.every;
            if !(a > 0.0 && b > 0.0 && a.is_finite() && b.is_finite()) {
                return Err(SceneError::new(format!(
                    "{name}: director — every (от, до) в секундах, оба больше 0"
                )));
            }
            let all = self.world.resource::<super::director::Happenings>();
            let Some(rows) = all.0.get(&d.table).cloned() else {
                let have: Vec<&str> = all.0.keys().map(String::as_str).collect();
                return Err(SceneError::new(format!(
                    "{name}: director — таблицы событий «{}» нет в «Данных» (нужны столбцы ves, komu, delat){}",
                    d.table,
                    if have.is_empty() {
                        String::new()
                    } else {
                        format!("; есть: {}", have.join(", "))
                    }
                )));
            };
            self.world
                .entity_mut(me)
                .insert(super::director::Director::new(
                    &d.table,
                    rows,
                    [a, b],
                    d.seed,
                ));
        }
        if let Some(d) = n.light_sensor {
            self.world.entity_mut(me).insert(super::lit::LightSensor {
                at: [d.at.0 as f32, d.at.1 as f32],
                level: d.level.max(0.0),
                lit: false,
            });
        }
        if let Some(b) = n.beam {
            self.world.entity_mut(me).insert(super::beams::Beam {
                color: b.light(),
                reach: b.reach.max(0.0),
                glow: b.glow.max(0.01),
            });
        }
        if let Some(m) = n.mirror {
            self.world
                .entity_mut(me)
                .insert(super::beams::Mirror { half: m.size * 0.5 });
        }
        if let Some(l) = n.lens {
            self.world.entity_mut(me).insert(super::beams::Lens {
                half: l.size * 0.5,
                bend: l.bend.to_radians(),
            });
        }
        if let Some(a) = &n.arena {
            self.world.entity_mut(me).insert(super::arena::Arena::of(a));
        }
        if let Some(s) = &n.steer {
            self.world.entity_mut(me).insert((
                super::steer::Steer {
                    speed: s.speed.max(0.0),
                    act: s.act.clone(),
                    next: 0,
                    angle: 0.0,
                },
                Dynamic,
            ));
        }
        if let Some(c) = n.checkpoint {
            self.world.entity_mut(me).insert(Checkpoint {
                half: [c.size.0 * 0.5, c.size.1 * 0.5],
                current: false,
            });
        }
        // Дверь этажа (Жн.10) без соседа: `@слева` не подставлен — дверь спрятана.
        if let Some(x) = &n.exit
            && x.to.trim().starts_with('@')
        {
            self.world.entity_mut(me).insert((Hidden, Dynamic));
        } else if let Some(x) = &n.exit {
            self.world.entity_mut(me).insert(super::signals::Exit {
                half: [x.size.0 * 0.5, x.size.1 * 0.5],
                to: Arc::new(crate::Travel {
                    level: x.to.trim().to_owned(),
                    point: x.point.trim().to_owned(),
                    finish: x.finish,
                }),
                inside: None,
            });
        }
        if let Some(s) = &n.sound {
            self.world.entity_mut(me).insert(super::signals::Speaker {
                file: s.file.trim().to_owned(),
                power: s.power as f32,
            });
        }
        if let Some(c) = n.counter {
            self.world.entity_mut(me).insert(Counter::of(c));
        }
        if let Some(t) = n.timer {
            self.world.entity_mut(me).insert(Timer {
                every: t.every,
                left: t.every,
            });
        }
        // Сюжет слушает предмет (9.14): нужны те же перемены, что и проводам.
        let heard = !n.name.is_empty() && self.world.resource::<StoryEars>().0.contains(&n.name);
        if !n.wires.is_empty() || heard {
            self.world.entity_mut(me).insert(Sender::of(n, heard));
        }
        if !n.story.is_empty() {
            self.world.entity_mut(me).insert(StoryLinks::of(&n.story));
            let shows = |a: crate::WireAction| {
                matches!(a, crate::WireAction::Hide | crate::WireAction::Show)
            };
            if n.story
                .iter()
                .any(|l| shows(l.action) || l.otherwise.is_some_and(shows))
            {
                self.world.entity_mut(me).insert(Dynamic);
            }
        }
        if n.props.get("hidden").and_then(crate::Prop::flag) == Some(true) {
            self.world.entity_mut(me).insert((Hidden, Dynamic));
        }
        if let Some((x, y)) = n.parallax {
            self.world
                .entity_mut(me)
                .insert(Parallax([x as f32, y as f32]));
        }
        if let Some(z) = &n.zone {
            let index = self.zones;
            self.zones += 1;
            self.world.entity_mut(me).insert((
                Zone {
                    half: [z.size.0 * 0.5, z.size.1 * 0.5],
                    field: z.field(),
                    index,
                    inside: Vec::new(),
                },
                Dynamic,
            ));
            // Акустика зоны (Зф.2): файл уже проверен при чтении (`SceneFile::check`).
            if let Some(a) = z.acoustics.as_ref().and_then(|a| a.resolve().ok()) {
                self.world
                    .entity_mut(me)
                    .insert(super::listen::ZoneSound(a));
            }
        }
        if let Some(p) = &n.player {
            let layer = self.layer_of(reyvec_game::layer::HERO);
            let rig = self
                .rig(p)
                .map_err(|m| SceneError::new(format!("{name}: {m}")))?;
            self.rig = Some(rig.clone());
            self.hero = Some(me);
            // Управляется первый герой файла.
            let controlled = self.heroes == 0;
            self.heroes += 1;
            self.world.entity_mut(me).insert((
                Player {
                    tuning: p.tuning(),
                    body: Body::new(placement.at),
                    spawn: placement.at,
                    attack: p.attack.tuning(),
                    fighter: Fighter::default(),
                    hits: 0,
                    anim: Animator::new(rig),
                    health: Health::new(p.hp),
                    god: false,
                    layer,
                    controlled,
                    keys: 0,
                    locked: p.locked.clone(),
                    view: p.view,
                    path: Vec::new(),
                    goal_spot: None,
                    dodge: p.dodge,
                    look: [1.0, 0.0],
                    shot: 0.0,
                    arm: p.weapon.clone(),
                    held: None,
                    force_dash: false,
                },
                Dynamic,
                skills::Caster::new(p.mana, p.mana_regen),
            ));
            if let Some(file) = &p.sprite {
                let set = self
                    .sprite(file)
                    .map_err(|m| SceneError::new(format!("{name}: {m}")))?;
                let mut images = self.world.resource_mut::<sprites::Images>();
                let ids = set.moves.iter().map(|m| images.index(&m.sheet)).collect();
                let half = p.size.1 * 0.5;
                self.world
                    .entity_mut(me)
                    .insert(sprites::HeroSprite::new(set, ids, half));
            }
        }
        if let Some(b) = &n.body {
            let (layer, mask) = self.layer_of(reyvec_game::layer::BODY);
            let mut res = self.world.resource_mut::<PhysicsRes>();
            let id = res.physics.add(
                placement.at,
                n.angle,
                [0.0, 0.0],
                &reyvec_game::physics::BodyDesc {
                    layer,
                    mask,
                    grab: n.props.get("grab").and_then(crate::Prop::flag) != Some(false),
                    ..b.physics()
                },
            );
            res.bodies.push(id);
            res.extra.add_body(&name, id);
            res.extra.add_joints(n, id);
            self.world.entity_mut(me).insert((PhysBody { id }, Dynamic));
            if n.joints.iter().any(|j| j.line.is_some()) {
                self.units()?;
            }
        }
        if let Some(soft) = &n.soft {
            self.world
                .resource_mut::<PhysicsRes>()
                .extra
                .add_soft(n, soft);
            self.units()?;
        }
        // Поведения (ЛА.2): у каждого своя `me`, `props` и `tags` общие.
        let list = n
            .behaviour_list()
            .map_err(|m| SceneError::new(format!("{name}: {m}")))?;
        if !list.is_empty() {
            // Снаряды скриптов (Дм.3) рисуются единичным кругом.
            self.scripted = true;
            let mut res = self.world.resource_mut::<ScriptRes>();
            let touch = n.dummy.map(|d| d.size).or(n.touch).unwrap_or((0.1, 0.1));
            let mut actors: Vec<reyvec_script::Actor> = Vec::new();
            let mut slots: Vec<usize> = Vec::new();
            for (slot, b) in list.iter().enumerate() {
                let path = reyvec_files::path_of(self.dir, &b.file);
                let id = res.scripts.load(&path);
                let actor = match actors.first() {
                    Some(first) => res.scripts.actor_beside(id, first),
                    None => res.scripts.actor(id),
                };
                let Some(actor) = actor else { continue };
                if actors.is_empty() {
                    let props = Props {
                        values: n.props.clone(),
                        tags: n.tags.clone(),
                        order: 0,
                    };
                    res.scripts
                        .set_props(&actor, &props.for_script(), &props.tags);
                    res.scripts.set_actor_name(&actor, &name, me.to_bits());
                }
                // Ручки предмета (Ил.9б) — поверх `params`, только объявленные скриптом.
                let declared: Vec<String> = res
                    .scripts
                    .declared(id)
                    .map(|d| d.params.iter().map(|p| p.name.clone()).collect())
                    .unwrap_or_default();
                let mut values = b.params.clone();
                for (k, v) in &n.knobs {
                    if declared.contains(k) {
                        values.insert(k.clone(), v.clone());
                    }
                }
                let level: Vec<(String, reyvec_script::PropValue)> = values
                    .iter()
                    .map(|(k, v)| (k.clone(), crate::PropScript::script(v)))
                    .collect();
                // Не тот вид — в ошибках скриптов (их положил set_params), лишний ключ —
                // в журнал.
                for p in res.scripts.set_params(&actor, &level) {
                    if !p.is_error() {
                        tracing::warn!("{name}, {}: {p}", b.file);
                    }
                }
                actors.push(actor);
                slots.push(slot);
            }
            if !actors.is_empty() {
                self.world.entity_mut(me).insert((
                    Scripted {
                        actors,
                        slots,
                        behaviours: list.len(),
                        touch: [touch.0, touch.1],
                        opacity: n.opacity,
                        collected: false,
                        touching: false,
                        inside: false,
                        walker: Default::default(),
                    },
                    Dynamic,
                ));
            }
        }
        if let Some(bone) = n.bone.as_deref()
            && self.in_player
            && let Some(rig) = &self.rig
            && let Some(owner) = self.hero
        {
            let Some(bone) = rig.bone(bone) else {
                return Err(SceneError::new(format!(
                    "{name}: кости «{bone}» нет в позах героя; есть: {}",
                    rig.names()
                )));
            };
            self.world.entity_mut(me).insert(BoneOf {
                owner,
                bone,
                base: placement,
            });
        }
        if let Some(d) = &n.dummy {
            let color = n
                .shapes
                .iter()
                .map(|s| {
                    let area = match s {
                        ShapeDesc::Rect { size, .. } => size.0 * size.1,
                        ShapeDesc::Circle { r, .. } => std::f64::consts::PI * r * r,
                        _ => 0.0,
                    };
                    (area, s.placement().2.0)
                })
                .fold((0.0, Color::WHITE), |a, b| if b.0 > a.0 { b } else { a })
                .1;
            let layer = self.layer_of(reyvec_game::layer::ENEMY);
            self.world.entity_mut(me).insert((
                Target {
                    dummy: Dummy {
                        fly: d.fly,
                        ..Dummy::new(placement.at, [d.size.0, d.size.1], d.hp, d.respawn)
                    },
                    opacity: n.opacity,
                    color,
                    contact: d.contact,
                    layer,
                    ragdoll: None,
                    boss: d.boss,
                },
                Dynamic,
            ));
            self.debris_pool()?;
        }
        for s in &n.solids {
            self.spawn(
                (
                    Placement {
                        at: [s.at.0, s.at.1],
                        ..Placement::IDENTITY
                    },
                    GlobalPlacement::ROOT,
                    Solid::rect([s.size.0 * 0.5, s.size.1 * 0.5], s.oneway, 0.0),
                ),
                Some(me),
            );
        }
        if let Some(tiles) = &n.tiles {
            let fail = |m: String| SceneError::new(format!("предмет «{name}», tiles: {m}"));
            let level = tiles.build().map_err(fail)?;
            for s in &level.solids {
                self.spawn(
                    (
                        Placement {
                            at: s.at,
                            ..Placement::IDENTITY
                        },
                        GlobalPlacement::ROOT,
                        Solid::rect(s.half, s.oneway, s.slope),
                    ),
                    Some(me),
                );
            }
            for shape in &level.shapes {
                let id = shape.shape_id(self.library, self.cache).map_err(fail)?;
                let (at, angle, color) = shape.placement();
                let order = self.next();
                self.spawn(
                    (
                        Placement {
                            at: [at.0, at.1],
                            angle,
                            ..Placement::IDENTITY
                        },
                        GlobalPlacement::ROOT,
                        VectorShape {
                            id,
                            tint: color.0,
                            order,
                            morph: None,
                        },
                    ),
                    Some(me),
                );
            }
        }
        if n.spin != 0.0 || n.swing.is_some() || n.bob.is_some() {
            self.world.entity_mut(me).insert((
                Motion {
                    base: placement,
                    spin: n.spin,
                    swing: n.swing.map(|w| (w.angle, w.period)),
                    bob: n.bob.map(|b| ([b.by.0, b.by.1], b.period)),
                },
                Dynamic,
            ));
        }
        for (j, shape) in n.shapes.iter().enumerate() {
            let id = shape
                .shape_id(self.library, self.cache)
                .map_err(|m| SceneError::new(format!("предмет «{name}», фигура {}: {m}", j + 1)))?;
            let (at, angle, color) = shape.placement();
            let order = self.next();
            let e = self.spawn(
                (
                    Placement {
                        at: [at.0, at.1],
                        angle,
                        ..Placement::IDENTITY
                    },
                    GlobalPlacement::ROOT,
                    VectorShape {
                        id,
                        tint: color.0,
                        order,
                        morph: None,
                    },
                ),
                Some(me),
            );
            let (solid, oneway) = shape.solid_flags();
            if solid || oneway {
                let mut s = match shape {
                    // Прямоугольник без скругления — как раньше (описанный, если не
                    // повёрнут, иначе настоящей формой).
                    ShapeDesc::Rect {
                        size, corner: 0.0, ..
                    } => Solid::rect([size.0 * 0.5, size.1 * 0.5], oneway, 0.0),
                    _ => {
                        let mut s = Solid::rect([0.0, 0.0], oneway, 0.0);
                        s.form = Some(Arc::new(shape.form()));
                        s
                    }
                };
                s.oneway = oneway;
                self.world.entity_mut(e).insert(s);
            }
        }
        // Кукла (9.6г) — после фигур: формы уже нарезаны, копии их только берут (номера
        // форм те же, что при подготовке сцены в фоне).
        if let Some(d) = &n.dummy
            && d.fall == crate::Fall::Ragdoll
        {
            let doll = self.ragdoll(n, &name)?;
            if let Some(mut t) = self.world.get_mut::<Target>(me) {
                t.ragdoll = Some(doll);
            }
        }
        for (j, shape) in n.strike.iter().enumerate() {
            let id = shape.shape_id(self.library, self.cache).map_err(|m| {
                SceneError::new(format!("предмет «{name}», взмах strike {}: {m}", j + 1))
            })?;
            let (at, angle, color) = shape.placement();
            let order = self.next();
            self.spawn(
                (
                    Placement {
                        at: [at.0, at.1],
                        angle,
                        opacity: 0.0,
                        ..Placement::IDENTITY
                    },
                    GlobalPlacement::ROOT,
                    VectorShape {
                        id,
                        tint: color.0,
                        order,
                        morph: None,
                    },
                    Strike,
                ),
                Some(me),
            );
        }
        for (j, p) in n.pictures.iter().enumerate() {
            let fail =
                |m: String| SceneError::new(format!("предмет «{name}», рисунок {}: {m}", j + 1));
            let drawing = self.picture(p).map_err(fail)?;
            let order = self.next();
            self.spawn(
                (
                    Placement {
                        at: [p.at.0, p.at.1],
                        angle: p.angle,
                        ..Placement::IDENTITY
                    },
                    GlobalPlacement::ROOT,
                    SvgPicture { drawing, order },
                ),
                Some(me),
            );
        }
        for (j, m) in n.morphs.iter().enumerate() {
            let fail = |e: String| {
                SceneError::new(format!("предмет «{name}», фигура Motif {}: {e}", j + 1))
            };
            let motif = self.motif(m).map_err(fail)?;
            let (id, track) = assets::pick_morph(&motif, m).map_err(fail)?;
            let order = self.next();
            self.spawn(
                (
                    Placement {
                        at: [m.at.0, m.at.1],
                        angle: m.angle,
                        scale: m.scale,
                        ..Placement::IDENTITY
                    },
                    GlobalPlacement::ROOT,
                    VectorShape {
                        id,
                        tint: m.color.map_or(Color::WHITE, |c| c.0),
                        order,
                        morph: Some(track),
                    },
                ),
                Some(me),
            );
        }
        for light in &n.lights {
            let order = self.next();
            self.spawn(
                (
                    Placement::IDENTITY,
                    GlobalPlacement::ROOT,
                    LightSource {
                        light: light.build(),
                        order,
                    },
                ),
                Some(me),
            );
        }
        for (j, fx) in n.effects.iter().enumerate() {
            let label = format!("предмет «{name}», эффект {}", j + 1);
            let file = Arc::new(load_effect(self.dir, fx, &label).map_err(SceneError::new)?);
            let order = self.next();
            self.spawn(
                (
                    Placement {
                        at: [fx.at.0, fx.at.1],
                        angle: fx.angle,
                        ..Placement::IDENTITY
                    },
                    GlobalPlacement::ROOT,
                    FlatFx { file, order },
                ),
                Some(me),
            );
        }
        let glow = n.props.get("glow").and_then(crate::Prop::flag) == Some(true);
        for object in &n.objects {
            let glowing;
            let object = if glow && !object.glow {
                glowing = crate::ObjectDesc {
                    glow: true,
                    ..object.clone()
                };
                &glowing
            } else {
                object
            };
            let order = self.next();
            let e = self.spawn(
                (
                    Placement::IDENTITY,
                    GlobalPlacement::ROOT,
                    SdfShape {
                        object: object.build(),
                        order,
                    },
                ),
                Some(me),
            );
            if object.solid {
                // Форма столкновения — сами круги и капсулы (без сглаживания стыков
                // `blend`: оно добавляет миллиметры, герою их не видно).
                let mut s = Solid::rect([0.0, 0.0], false, 0.0);
                s.form = Some(Arc::new(object.form()));
                self.world.entity_mut(e).insert(s);
            }
        }
        // Твёрдое этого предмета — в его слое.
        let level = self.layer_of(reyvec_game::layer::LEVEL);
        let mut q = self.world.query::<&mut Solid>();
        for mut s in q.iter_mut(self.world) {
            if s.layer.is_none() {
                s.layer = Some(level);
            }
        }
        let was = self.in_player;
        self.in_player |= n.player.is_some();
        for (j, child) in n.children.iter().enumerate() {
            self.node(child, Some(me), &format!("{name} → предмет {}", j + 1))?;
        }
        self.in_player = was;
        self.layer = outer_layer;
        Ok(me)
    }
}

/// Читает файл эффекта (Эф.3б): `engine:/` — полка движка, иначе от папки сцены.
pub(super) fn load_effect(
    dir: Option<&std::path::Path>,
    fx: &crate::EffectDesc,
    label: &str,
) -> Result<reyvec_frame::FlatEffectFile, String> {
    if fx.fx.trim().is_empty() {
        return Err(format!(
            "{label}: какой эффект — fx: \"engine:/fx/ogon.slang\""
        ));
    }
    if !(fx.size.0 > 0.0 && fx.size.1 > 0.0) {
        return Err(format!("{label}: size — ширина и высота больше нуля"));
    }
    let file = reyvec_files::path_of(dir, &fx.fx);
    let source = std::fs::read_to_string(&file)
        .map_err(|e| format!("{label}: файл эффекта {}: {e}", file.display()))?;
    if !source.contains("effect(") {
        return Err(format!(
            "{label}: в {} нет функции effect(uv, size, time)",
            fx.fx
        ));
    }
    Ok(reyvec_frame::FlatEffectFile {
        path: fx.fx.clone(),
        look: reyvec_fx::look(&source, &fx.args),
        source: source.into(),
        glow: fx.glow,
        fade: fx.fade,
        size: [fx.size.0 as f32, fx.size.1 as f32],
    })
}
