//! Снимок мира для рисования: фигуры по глубине, свет и SDF-объекты в координатах сцены.

use super::*;

/// Что рисуется в векторном слое: фигура или рисунок SVG.
pub(super) enum Drawn<'a> {
    Shape(&'a VectorShape),
    Picture(&'a SvgPicture),
    /// Герой из листов кадров (Дм.1в) и его порядок.
    Sprite(&'a super::HeroSprite, u32),
    /// Значок предмета (Жн.2).
    Icon(&'a super::sprites::ItemPicture),
    /// Нитки мягких тел и сочленений (6.13): поверх всего на своей глубине.
    Free(&'a phys::FreeItem),
}

impl Drawn<'_> {
    pub(super) fn order(&self) -> u32 {
        match self {
            Self::Shape(s) => s.order,
            Self::Picture(p) => p.order,
            Self::Sprite(_, order) => *order,
            Self::Icon(_) => u32::MAX - 2,
            Self::Free(_) => u32::MAX,
        }
    }
}

/// Предметы с разговором, которые видно (МС.4): имя, диалог, область касания, место.
type Talkers<'w, 's> = Query<
    'w,
    's,
    (
        Option<&'static Name>,
        &'static super::signals::Talker,
        &'static TouchArea,
        &'static GlobalPlacement,
    ),
    Without<Hidden>,
>;

/// Монеты уровня (Дм.8): взятая монета спрятана (метка `Hidden`).
type Coins<'w, 's> = Query<'w, 's, (&'static super::details::KeyItem, Has<Hidden>)>;

/// Цели и враги с именами (И.9; имя — для полоски хозяина уровня, Дм.8).
type Targets<'w, 's> = Query<'w, 's, (&'static Target, Option<&'static Name>)>;

/// Подсказки, которые видно (Дм.8с): текст и где касание.
type Hints<'w, 's> = Query<
    'w,
    's,
    (
        &'static super::signals::Hint,
        &'static TouchArea,
        &'static GlobalPlacement,
        Option<&'static super::signals::Spot>,
    ),
    Without<Hidden>,
>;

type Pictures<'w, 's> = Query<'w, 's, (&'static SvgPicture, &'static GlobalPlacement)>;
type Sprites<'w, 's> = Query<'w, 's, (&'static super::HeroSprite, &'static GlobalPlacement)>;
type Icons<'w, 's> = Query<
    'w,
    's,
    (
        &'static super::sprites::ItemPicture,
        &'static GlobalPlacement,
    ),
    Without<Hidden>,
>;
/// Эффекты из библиотеки (Эф.3б) и где их сущности.
type FlatEffects<'w, 's> = Query<'w, 's, (&'static FlatFx, &'static GlobalPlacement)>;

/// События, звуки, переход, музыка, картинки и снаряды мира.
type GameRes<'w> = (
    Res<'w, Events>,
    Res<'w, SoundFiles>,
    (Res<'w, signals::TravelWish>, Res<'w, signals::MenuWish>),
    (Res<'w, Music>, Res<'w, LevelAcoustics>),
    Res<'w, super::Images>,
    Res<'w, super::shots::Shots>,
);

/// Снимок для рисования.
#[allow(clippy::too_many_arguments)]
pub(super) fn collect(
    shapes: Query<(&VectorShape, &GlobalPlacement)>,
    (pictures, sprites, icons): (Pictures, Sprites, Icons),
    (lights, beams): (
        Query<(&LightSource, &GlobalPlacement)>,
        Option<Res<super::beams::BeamLights>>,
    ),
    objects: Query<(&SdfShape, &GlobalPlacement)>,
    settings: Res<Settings>,
    time: Res<SceneTime>,
    players: Query<&Player>,
    (targets, talkers, coins, hints): (Targets, Talkers, Coins, Hints),
    (solids, camera): (Res<Solids>, Res<super::walking::SceneCamera>),
    (press, input): (Res<LastPress>, Res<GameInput>),
    combat: Res<Combat>,
    (events, sounds, (travel, menu), (music, acoustics), images, shots): GameRes,
    scripts: Res<ScriptRes>,
    scripted: Query<(), With<Scripted>>,
    (phys, water, earth, effects): (
        Res<PhysicsRes>,
        Res<water::WaterRes>,
        Res<earth::EarthRes>,
        FlatEffects,
    ),
    mut snapshot: ResMut<Snapshot>,
) {
    let mut free = Vec::new();
    phys.extra.draw(&phys.physics, &mut free);
    let units = match (
        phys.extra.unit_rect,
        phys.extra.unit_tri,
        phys.extra.unit_circle,
    ) {
        (Some(rect), Some(tri), Some(circle)) => Some(water::WaterUnits { rect, tri, circle }),
        _ => None,
    };
    water.draw(units, &mut free);
    shots.draw(phys.extra.unit_circle, &mut free);
    let mut drawn: Vec<(Drawn, &GlobalPlacement)> = shapes
        .iter()
        .map(|(s, g)| (Drawn::Shape(s), g))
        .chain(pictures.iter().map(|(p, g)| (Drawn::Picture(p), g)))
        // Кадр героя — поверх его фигур (если они есть) на той же глубине.
        .chain(
            sprites
                .iter()
                .map(|(s, g)| (Drawn::Sprite(s, u32::MAX - 1), g)),
        )
        .chain(icons.iter().map(|(p, g)| (Drawn::Icon(p), g)))
        .chain(free.iter().map(|f| (Drawn::Free(f), &f.place)))
        .collect();
    drawn.sort_by(|a, b| {
        a.1.depth
            .total_cmp(&b.1.depth)
            .then(a.0.order().cmp(&b.0.order()))
    });
    let mut items = Vec::with_capacity(drawn.len() + 8);
    let mut shape_count = 0;
    // Слой: подряд идущие фигуры одной группы с одинаковой тенью и прозрачностью.
    let mut open: Option<(u64, bool, f32)> = None;
    // Подряд идущие движущиеся фигуры: метки ставятся на сменах, независимо от слоёв.
    let mut moving = false;
    // Дальность фигур подряд (Дм.8ж): метка `Parallax` ставится на сменах.
    let mut far = [1.0f32, 1.0];
    for (what, g) in &drawn {
        if g.opacity <= 0.0 {
            // Не видно (взмах вне удара, разбитый манекен): не рисуется и не даёт тени.
            continue;
        }
        let dynamic = g.dynamic || matches!(what, Drawn::Shape(s) if s.morph.is_some());
        if dynamic != moving {
            items.push(if dynamic {
                SceneItem::BeginDynamic
            } else {
                SceneItem::EndDynamic
            });
            moving = dynamic;
        }
        let key = (g.group, g.shadow, g.opacity);
        if open != Some(key) {
            if open.is_some() {
                items.push(SceneItem::EndLayer);
                open = None;
            }
            if g.shadow || g.opacity < 1.0 {
                items.push(SceneItem::BeginLayer {
                    opacity: g.opacity,
                    blend: BlendMode::Normal,
                    casts_shadow: g.shadow,
                });
                open = Some(key);
            }
        }
        if g.parallax != far {
            items.push(SceneItem::Parallax(g.parallax));
            far = g.parallax;
        }
        match what {
            Drawn::Shape(shape) => {
                shape_count += 1;
                let mut instance =
                    Instance::new(shape.id, g.affine).with_tint(flashed(shape.tint, g.flash));
                if let Some(track) = &shape.morph {
                    instance = instance.with_morph(track.at(time.0));
                }
                items.push(instance.into());
            }
            Drawn::Picture(p) => {
                shape_count += p.drawing.shape_count;
                items.extend(p.drawing.placed(g.affine));
            }
            Drawn::Sprite(s, _) => {
                if let Some(image) = s.item(g) {
                    items.push(image.into());
                }
            }
            Drawn::Icon(p) => items.push(p.item(g).into()),
            Drawn::Free(f) => {
                shape_count += 1;
                items.push(Instance::new(f.id, f.affine).with_tint(f.tint).into());
            }
        }
    }
    if open.is_some() {
        items.push(SceneItem::EndLayer);
    }
    if moving {
        items.push(SceneItem::EndDynamic);
    }
    if far != [1.0, 1.0] {
        items.push(SceneItem::Parallax([1.0, 1.0]));
    }

    // Спрятанный предмет (9.9) не светит и не рисует SDF-объекты.
    let mut lit: Vec<(u32, SceneLight)> = lights
        .iter()
        .filter(|(_, g)| !g.hidden)
        .map(|(l, g)| (l.order, place_light(&l.light, g)))
        .chain(
            beams
                .iter()
                .flat_map(|b| b.0.iter().map(|l| (u32::MAX, *l))),
        )
        .collect();
    lit.sort_by_key(|(o, _)| *o);
    let mut sdf: Vec<(u32, SceneObject)> = objects
        .iter()
        .filter(|(_, g)| !g.hidden)
        .map(|(o, g)| (o.order, place_object(&o.object, g)))
        .collect();
    sdf.sort_by_key(|(o, _)| *o);
    let jellies = phys.extra.jelly_objects(&phys.physics);

    let mut fx: Vec<_> = effects
        .iter()
        .filter(|(_, g)| !g.hidden && g.opacity > 0.0)
        .collect();
    fx.sort_by(|a, b| {
        a.1.depth
            .total_cmp(&b.1.depth)
            .then(a.0.order.cmp(&b.0.order))
    });
    let effects = fx.into_iter().map(|(f, g)| flat_effect(f, g)).collect();

    snapshot.0 = Scene {
        effects,
        // Ставит `SceneWorld::snapshot`.
        generation: 0,
        background: settings.background,
        ambient: settings.ambient,
        shapes: shape_count,
        items,
        lights: lit.into_iter().map(|(_, l)| l).collect(),
        objects: sdf.into_iter().map(|(_, o)| o).chain(jellies).collect(),
        entities: 0,
        // Управляемый герой (9.13б): за ним камера, его здоровье на экране.
        player: players
            .iter()
            .max_by_key(|p| p.controlled)
            .map(|p| PlayerView {
                at: [p.body.pos[0] as f32, p.body.pos[1] as f32],
                vel: [p.body.vel[0] as f32, p.body.vel[1] as f32],
                on_ground: p.body.on_ground,
                hanging: p.body.on_ledge(),
                solids: solids.0.len(),
                striking: p.fighter.striking(),
                swings: p.fighter.swings,
                hits: p.hits,
                anim: if p.anim.attacking() {
                    "бьёт"
                } else {
                    p.anim.clip().label()
                },
                hp: p.health.hp,
                max_hp: p.health.max,
                invulnerable: p.health.invulnerable > 0.0,
                size: [p.tuning.size[0] as f32, p.tuning.size[1] as f32],
                god: p.god,
                keys: p.keys,
            }),
        camera: camera.0.clone(),
        game: reyvec_frame::GameView {
            targets: targets.iter().map(|(t, _)| target_view(t)).collect(),
            boss: targets
                .iter()
                .find(|(t, _)| t.boss && t.dummy.alive())
                .map(|(t, name)| reyvec_frame::BossView {
                    name: name.map_or("", |n| n.as_str()).to_owned(),
                    target: target_view(t),
                }),
            talkers: talkers
                .iter()
                .map(|(name, talker, area, g)| {
                    let b = super::props::area_in(g, area.0, area.1);
                    reyvec_frame::TalkerView {
                        name: name.map_or("", |n| n.as_str()).to_owned(),
                        dialog: talker.0.clone(),
                        at: [((b.min[0] + b.max[0]) * 0.5) as f32, b.max[1] as f32],
                    }
                })
                .collect(),
            // Герой по щелчку (Жн.14): курсор над готовым «Местом» — окно покажет руку.
            cursor_on_spot: players
                .iter()
                .any(|p| p.controlled && p.view == crate::HeroView::Click)
                && input.0.aim().is_some_and(|at| {
                    hints.iter().any(|(_, area, g, spot)| {
                        let b = super::props::area_in(g, area.0, area.1);
                        spot.is_some_and(|s| s.ready())
                            && (b.min[0]..=b.max[0]).contains(&at[0])
                            && (b.min[1]..=b.max[1]).contains(&at[1])
                    })
                }),
            // Герой по щелчку (Жн.5): пока зажат Пробел, над всеми «Местами» — подписи.
            spots: players
                .iter()
                .find(|p| {
                    p.controlled
                        && p.view == crate::HeroView::Click
                        && input.0.held(reyvec_game::Action::Jump)
                })
                .map(|_| {
                    hints
                        .iter()
                        .filter_map(|(_, area, g, spot)| {
                            let s = spot.filter(|s| s.ready())?;
                            let b = super::props::area_in(g, area.0, area.1);
                            Some(reyvec_frame::SpotView {
                                text: s.label(),
                                at: [((b.min[0] + b.max[0]) * 0.5) as f32, b.max[1] as f32],
                            })
                        })
                        .collect()
                })
                .unwrap_or_default(),
            hint: players.iter().max_by_key(|p| p.controlled).and_then(|p| {
                let body = p.body.bounds(&p.tuning);
                let near = hints.iter().find_map(|(h, area, g, spot)| {
                    if !super::props::area_in(g, area.0, area.1).overlaps(&body) {
                        return None;
                    }
                    match spot {
                        Some(s) => s.text(time.0),
                        None => Some(h.0.clone()),
                    }
                });
                if near.is_some() || !p.controlled || p.view != crate::HeroView::Click {
                    return near;
                }
                // Герой по щелчку (Жн.14): курсор над «Местом» — что сделает щелчок.
                let at = input.0.aim()?;
                hints.iter().find_map(|(_, area, g, spot)| {
                    let s = spot?;
                    let b = super::props::area_in(g, area.0, area.1);
                    ((b.min[0]..=b.max[0]).contains(&at[0])
                        && (b.min[1]..=b.max[1]).contains(&at[1]))
                    .then(|| s.hover_text(time.0))
                    .flatten()
                })
            }),
            coins: coins
                .iter()
                .filter(|(k, _)| k.coin)
                .fold([0, 0], |[taken, all], (_, hidden)| {
                    [taken + u32::from(hidden), all + 1]
                }),
            actions: settings.actions.clone(),
            travel: travel.0.clone(),
            menu: menu.0,
        },
        input_stamp: press.0,
        shake: if combat.shake_time > 0.0 {
            (combat.shake * combat.shake_left / combat.shake_time) as f32
        } else {
            0.0
        },
        events: events.list.iter().copied().collect(),
        solids: solids.0.clone(),
        solids_dynamic: solids.1.clone(),
        obstacles: {
            let mut out = Vec::new();
            for s in solids.2.iter().chain(&phys.surfaces) {
                reyvec_game::obstacle::obstacles(s, phys.step_dt, &mut out);
            }
            out
        },
        scripts: crate::ScriptInfo {
            files: scripts.scripts.len(),
            actors: scripted.iter().count(),
            reloads: scripts.scripts.reloads,
            errors: scripts.scripts.errors(),
            memory: scripts.scripts.memory(),
            step_ms: scripts.step_ms,
        },
        physics: phys.extra.stats,
        water: water.info(),
        earth: earth.info(),
        sounds: sounds.list.clone(),
        images: images.0.clone(),
        music: music.0.clone(),
        acoustics: acoustics.here,
    };
}

/// Цвет фигуры во вспышке `flash` (от 0 до 1): ближе к яркому белому.
pub(super) fn flashed(c: Color, flash: f32) -> Color {
    if flash <= 0.0 {
        return c;
    }
    let k = flash.min(1.0);
    let to = |v: f32| v + (1.6 - v) * k;
    Color {
        r: to(c.r),
        g: to(c.g),
        b: to(c.b),
        a: c.a,
    }
}

pub(super) fn place_light(l: &SceneLight, g: &GlobalPlacement) -> SceneLight {
    let s = g.scale as f32;
    match l.kind {
        LightKind::Local => SceneLight {
            a: g.point(l.a),
            b: g.point(l.b),
            reach: l.reach * s,
            softness: l.softness * s,
            ..*l
        },
        LightKind::Directional => {
            // Направление поворачивается вместе с предметом, сдвиг на него не действует.
            let c = g.affine.as_coeffs();
            let (x, y) = (f64::from(l.a[0]), f64::from(l.a[1]));
            let (dx, dy) = (c[0] * x + c[2] * y, c[1] * x + c[3] * y);
            let len = dx.hypot(dy).max(1e-9);
            SceneLight {
                a: [(dx / len) as f32, (dy / len) as f32],
                ..*l
            }
        }
    }
}

pub(super) fn place_object(o: &SceneObject, g: &GlobalPlacement) -> SceneObject {
    let s = g.scale as f32;
    let mut out = o.clone();
    for p in &mut out.parts {
        p.a = g.point(p.a);
        p.b = g.point(p.b);
        p.r *= s;
    }
    out.k *= s;
    out.color[3] *= g.opacity;
    out
}

/// Цель для снимка сцены: где она, размер и здоровье (И.9).
fn target_view(t: &Target) -> crate::TargetView {
    let d = &t.dummy;
    crate::TargetView {
        at: [d.body.pos[0] as f32, d.body.pos[1] as f32],
        size: [d.tuning.size[0] as f32, d.tuning.size[1] as f32],
        hp: d.hp,
        max_hp: d.max_hp,
        alive: d.alive(),
    }
}

/// Эффект (Эф.3б) в снимке: середина и половины сторон в координатах сцены.
pub(super) fn flat_effect(f: &FlatFx, g: &GlobalPlacement) -> reyvec_frame::FlatEffect {
    let [a, b, c, d, e, ff] = g.affine.as_coeffs();
    let [w, h] = [
        f64::from(f.file.size[0]) * 0.5,
        f64::from(f.file.size[1]) * 0.5,
    ];
    reyvec_frame::FlatEffect {
        file: f.file.clone(),
        center: [e as f32, ff as f32],
        right: [(a * w) as f32, (b * w) as f32],
        up: [(c * h) as f32, (d * h) as f32],
        opacity: g.opacity,
    }
}
