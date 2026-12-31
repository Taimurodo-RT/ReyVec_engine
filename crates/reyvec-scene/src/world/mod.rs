//! Мир сцены на `bevy_ecs` (этап 5.2, разделён на части в 9.1).
//!
//! Каждый предмет файла — сущность с местом ([`Placement`]); его фигуры, источники света
//! и SDF-объекты — дочерние сущности (связь `ChildOf`), вложенные предметы тоже.
//!
//! Части мира:
//!
//! - `parts` — компоненты предметов, ресурсы шага и постоянные;
//! - `spawn` — сборка мира из файла сцены;
//! - `places` — движение по времени, позы костей, твёрдые прямоугольники, итоговые места;
//! - `sheet` — лист в объёме: сечение объёма 3D как твёрдое сцены (С.3);
//! - `play` — герой и враги: контроллер, удар, попадания;
//! - `physics` и `phys` — шаг Rapier, обломки, полигон (сочленения, мягкие тела, мышь);
//! - `scripts` — скрипты Luau и сюжет;
//! - `draw` — снимок для рисования ([`Scene`]).
//!
//! Шаг логики — системы одна за другой (см. [`SceneWorld::new`]): движение → итоговые
//! места → твёрдое → герой и враги → физика → скрипты → сюжет → вид боя → кости →
//! итоговые места ещё раз → снимок. Рисование читает только снимок, а не сам мир
//! (решение 0010).

use bevy_ecs::hierarchy::{ChildOf, Children};
use bevy_ecs::name::Name;
use bevy_ecs::prelude::*;
use std::sync::Arc;

use reyvec_svg::SvgDrawing;
use reyvec_vector::{Affine, BlendMode, Color, Instance, SceneItem, ShapeId, ShapeLibrary};

use reyvec_game::anim::AnimInput;
use reyvec_game::physics::{BodyId, Physics};
use reyvec_game::{
    Aabb, Action, Animator, AttackTuning, Body, Collider, Dummy, Fighter, Health, Hurt, InputFrame,
    Intent, Space, Surface, Tuning,
};

use crate::assets::{self, MorphTrack};

mod phys;

mod arena;
mod beams;
mod blocks;
mod debug;
mod details;
pub(crate) mod documents;
mod inspect;
pub(crate) use details::bot_sight;
mod draw;
mod earth;
mod listen;
pub(crate) mod live;
mod puzzle;
pub use earth::ShapeMail;
mod craft;
pub(crate) mod director;
mod levelup;
mod lit;
pub(crate) mod matter;
mod parts;
mod physics;
mod places;
mod play;
mod props;
mod ragdoll;
mod save;
mod script_api;
mod scripts;
mod sheet;
pub(crate) mod shots;
pub(crate) mod signals;
pub(crate) mod skills;
mod spawn;
mod speak;
mod sprites;
mod steer;
mod time_machine;
pub use sprites::HeroSprite;
use sprites::{Images, sprite_frames};
mod walking;
mod water;

use crate::{
    Background, GameEvent, LightKind, NodeDesc, PlayerView, Scene, SceneError, SceneFile,
    SceneLight, SceneObject, ShapeCache, ShapeDesc,
};
pub use debug::{SceneDebug, SignalNote};
use draw::*;
pub use parts::*;
pub use phys::Pointer;
use physics::*;
use places::*;
use play::*;
pub use props::Props;
use props::{Hazard, hazards};
pub use ragdoll::Ragdoll;
pub use save::{
    BodyState, DirectorState, HeroState, ItemState, SAVE_FORMAT, SAVE_VERSION, SaveId, SaveKey,
    SaveState,
};
use script_api::{script_commands, script_view};
use scripts::*;
pub use sheet::SheetLink;
use sheet::{SheetRes, sheet_pushes, sheet_solids};
pub use signals::{Button, Checkpoint, Counter, Door, Mover, STATION_HERE, station_key};
use signals::{Logic, Sender, StoryLinks, Timer, signals, story_links, talk_by_key, travel};
use spawn::*;
use water::{WaterRes, water_step};

/// Что герои несут с уровня на уровень (Пр.3): по записи на героя, по порядку в файле.
/// Список, а не один герой: героев в сцене бывает несколько (9.13б, игра вдвоём).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Carry {
    pub heroes: Vec<HeroCarry>,
}

/// Что несёт один герой: имя предмета-героя, здоровье, управляется ли он.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HeroCarry {
    pub name: String,
    pub hp: u32,
    pub controlled: bool,
}

/// Полный путь файла музыки `name` (путь от папки сцены); пустое имя — музыки нет.
pub(super) fn music_path(dir: Option<&std::path::Path>, name: &str) -> Option<Arc<str>> {
    let name = name.trim();
    (!name.is_empty()).then(|| {
        reyvec_files::path_of(dir, name)
            .to_string_lossy()
            .into_owned()
            .into()
    })
}

/// Мир сцены: сущности из файла и расписание систем.
pub struct SceneWorld {
    world: World,
    schedule: Schedule,
    entities: usize,
    /// Номер мира (см. [`Scene::generation`]).
    generation: u64,
}

/// Счётчик миров: у каждого построенного мира свой номер, начиная с 1.
static GENERATION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

impl SceneWorld {
    /// Строит мир по файлу. Новые формы фигур нарезаются в `library`.
    pub fn new(
        file: &SceneFile,
        library: &mut ShapeLibrary,
        cache: &mut ShapeCache,
    ) -> Result<Self, SceneError> {
        cache.begin_use();
        let a = file.ambient.0;
        let mut world = World::new();
        world.insert_resource(Settings {
            background: file.background,
            ambient: [a.r, a.g, a.b],
            actions: Arc::new(file.actions.clone()),
            action_names: file.action_names(),
        });
        world.init_resource::<Snapshot>();
        world.init_resource::<Solids>();
        world.init_resource::<SheetRes>();
        world.init_resource::<GameInput>();
        world.init_resource::<LastPress>();
        world.init_resource::<Combat>();
        world.init_resource::<shots::Shots>();
        world.init_resource::<Pending>();
        world.init_resource::<Events>();
        world.init_resource::<Images>();
        world.insert_resource(SoundFiles {
            dir: file.dir.clone(),
            list: Arc::default(),
        });
        world.insert_resource(Music(
            file.music
                .as_deref()
                .and_then(|m| music_path(file.dir.as_deref(), m)),
        ));
        let acoustics = file.acoustics().unwrap_or_default();
        world.insert_resource(LevelAcoustics {
            // Файл уже проверен при чтении (`SceneFile::check`).
            file: acoustics,
            script: None,
            here: acoustics,
        });
        world.init_resource::<Logic>();
        world.init_resource::<signals::TravelWish>();
        world.init_resource::<signals::MenuWish>();
        world.init_resource::<puzzle::MoveMark>();
        world.init_resource::<blocks::BlockMouse>();
        if file.puzzle.is_some() {
            world.init_resource::<puzzle::Puzzle>();
        }
        world.init_resource::<signals::Mail>();
        world.insert_resource(LastStep(0.0));
        world.insert_resource(StoryClock(0.0));
        world.insert_resource(PhysicsRes {
            physics: Physics::new(reyvec_game::Tuning::default().gravity()),
            bodies: Vec::new(),
            surfaces: Vec::new(),
            presses: Vec::new(),
            step_dt: 0.0,
            pushes: Vec::new(),
            dt: 0.0,
            breaks: Vec::new(),
            pieces: Vec::new(),
            seed: 0x5eed,
            extra: phys::Extra::default(),
            knocks: std::collections::HashMap::new(),
            hands: std::collections::HashMap::new(),
            fallen: Vec::new(),
            grab: None,
            taken: Vec::new(),
        });
        let mut scripts = reyvec_script::Scripts::new();
        // Папки проекта, которые мир перечитывает на лету (Д.15).
        let mut live = live::LiveFiles {
            until_check: live::CHECK_STEPS,
            ..Default::default()
        };
        // Сюжет проекта (Сю.5): папка `story/` рядом со сценой или выше.
        if let Some(story_dir) = file.dir.as_deref().and_then(find_story_dir) {
            let (story, ears, wrong) = live::load_story(&story_dir);
            scripts.set_story(story);
            if let Some(host) = scripts.story() {
                let mut h = reyvec_script::lock_story(host);
                for p in wrong {
                    h.problem(p);
                }
            }
            world.insert_resource(StoryEars(ears.into_iter().collect()));
            live.story = Some(live::FolderWatch::new(&story_dir, live::is_story_file));
        } else {
            world.init_resource::<StoryEars>();
        }
        // Таблицы данных игры (Д.3): папка `data/` рядом со сценой или выше.
        let mut items = live::Items::default();
        let mut materials = matter::Materials::default();
        let mut happenings = director::Happenings::default();
        let mut recipes = craft::Recipes::default();
        let mut levels = levelup::HeroLevels::default();
        let mut skills = skills::Skills::default();
        let mut documents = documents::Documents::default();
        if let Some(data_dir) = file.dir.as_deref().and_then(find_data_dir) {
            (
                items, materials, happenings, recipes, levels, skills, documents,
            ) = live::load_data(&mut scripts, &data_dir);
            live.data = Some(live::FolderWatch::new(
                &data_dir,
                reyvec_data::is_table_file,
            ));
        }
        world.insert_resource(live);
        world.insert_resource(items);
        world.insert_resource(materials);
        world.insert_resource(happenings);
        world.insert_resource(recipes);
        world.insert_resource(levels);
        world.insert_resource(skills);
        world.insert_resource(documents);
        world.init_resource::<matter::Swings>();
        world.insert_resource(ScriptRes {
            scripts,
            until_check: SCRIPT_CHECK_STEPS,
            step_ms: 0.0,
            node_log: Default::default(),
        });
        let mut spawner = Spawner {
            world: &mut world,
            library,
            cache,
            dir: file.dir.as_deref(),
            order: 0,
            entities: 0,
            scripted: false,
            in_player: false,
            rig: None,
            hero: None,
            heroes: 0,
            layers: crate::Layers::of(&file.collision).map_err(SceneError::new)?,
            layer: None,
            zones: 0,
        };
        // Источники и объекты верхнего уровня (способ 5.1) — в общем корне без места.
        let root = NodeDesc {
            id: None,
            name: "сцена".into(),
            at: (0.0, 0.0),
            depth: 0.0,
            angle: 0.0,
            scale: 1.0,
            shadow: None,
            opacity: 1.0,
            shapes: Vec::new(),
            lights: file.lights.clone(),
            objects: file.objects.clone(),
            effects: file.effects.clone(),
            children: NodeDesc::all(file),
            spin: 0.0,
            swing: None,
            bob: None,
            pictures: Vec::new(),
            morphs: Vec::new(),
            solids: Vec::new(),
            tiles: None,
            player: None,
            strike: Vec::new(),
            dummy: None,
            bone: None,
            script: None,
            behaviours: Vec::new(),
            touch: None,
            body: None,
            joints: Vec::new(),
            soft: None,
            repeat: None,
            spawn: None,
            layer: None,
            zone: None,
            props: Default::default(),
            tags: Vec::new(),
            button: None,
            door: None,
            timer: None,
            wires: Vec::new(),
            path: None,
            checkpoint: None,
            key: false,
            coin: false,
            heal: 0,
            remember: None,
            item: None,
            barrier: None,
            spot: None,
            block: None,
            station: None,
            light_sensor: None,
            material: None,
            emit: None,
            director: None,
            craft: None,
            beam: None,
            mirror: None,
            lens: None,
            steer: None,
            arena: None,
            spring: None,
            parallax: None,
            crumble: None,
            exit: None,
            sound: None,
            start: false,
            counter: None,
            part: None,
            story: Vec::new(),
            talk: None,
            hint: None,
            speak: None,
            pump: None,
            sensor: None,
            knobs: Default::default(),
            brain: true,
        };
        spawner.node(&root, None, "сцена")?;
        // Круг нужен и снарядам: стреляют скрипты врагов и оружие героя (Жн.16).
        let hero = spawner
            .world
            .query::<&Player>()
            .iter(spawner.world)
            .next()
            .is_some();
        if !file.water.is_empty() || spawner.scripted || hero {
            spawner.units()?;
        }
        spawner.earth(&file.earth)?;
        let entities = spawner.entities;
        let lights_asked = spawner.scripted;
        world.insert_resource(WaterRes::new(&file.water)?);
        world.insert_resource(walking::WalkRes::of(file));
        if let Some(seed) = file.autoplay {
            let bot = crate::bots::Bot::new(seed);
            let bot = match (&file.dir, &file.title) {
                (Some(dir), Some(title)) => bot.in_project(dir, title),
                _ => bot,
            };
            world.insert_resource(bot);
        }
        world.insert_resource(walking::ClickUse::default());
        world.insert_resource(time_machine::TimeMachine::default());
        world.insert_resource(walking::SceneCamera(
            file.camera.as_ref().map(|c| std::sync::Arc::new(c.rig())),
        ));
        // Контуры фигур для света на процессоре (Жн.18): нужны датчикам света и скриптам.
        let sensors = world
            .query::<&lit::LightSensor>()
            .iter(&world)
            .next()
            .is_some();
        if lights_asked || sensors {
            lit::Outlines::gather(&mut world, library);
        }
        // Вода клеток не течёт сквозь землю (10.7).
        earth::water_walls(&mut world, None);
        {
            // Сочленения и мягкие тела — когда все тела уже есть.
            let mut res = world.resource_mut::<PhysicsRes>();
            let res = &mut *res;
            res.extra.resolve(&mut res.physics);
            if let Some(e) = res.extra.errors.first() {
                return Err(SceneError::new(e.clone()));
            }
        }
        // Ключи сохранения (Сб.1) — когда все предметы уже есть.
        save::assign_keys(&mut world);
        // Провода (9.9) — когда все предметы уже есть.
        signals::resolve(&mut world)?;
        director::resolve(&mut world)?;
        levelup::sync_health(&mut world);
        // Связи с сюжетом (9.14): сюжет есть, условия разбираются.
        signals::check_story_links(&mut world)?;
        signals::check_talkers(&mut world)?;
        speak::setup(&mut world, file.dir.as_deref())?;
        // Точка появления (9.11): управляемый герой стоит ногами на её месте (остальные —
        // там, где они в файле).
        if let Some(n) = file.nodes.iter().find(|n| n.start) {
            let mut q = world.query::<&mut Player>();
            for mut p in q.iter_mut(&mut world).filter(|p| p.controlled) {
                let at = [n.at.0, n.at.1 + p.tuning.half()[1]];
                p.spawn = at;
                p.body = Body::new(at);
            }
        }
        let mut schedule = Schedule::default();
        world.init_resource::<SceneTime>();
        // Места считаются дважды: сначала для всего, что движется само (платформы едут
        // до того, как шагает персонаж, и везут его в том же шаге), потом для персонажа.
        schedule.add_systems(
            (
                animate,
                travel,
                propagate,
                (gather_solids, sheet_solids).chain(),
                talk_by_key,
                (play, sheet_pushes).chain(),
                (
                    hazards,
                    shots::fly_shots,
                    details::keys_and_locks,
                    details::crumble,
                    details::springs,
                    details::barriers,
                    blocks::blocks,
                    blocks::turns,
                    steer::steer,
                    arena::arenas,
                    signals::left_station,
                )
                    .chain(),
                signals,
                earth::earth_step,
                physics_step,
                water_step,
                script_view,
                (live::live_files, run_scripts).chain(),
                script_commands,
                drive_story,
                story_links,
                combat_look,
                (pose_bones, sprite_frames).chain(),
                propagate_again,
                (listen::listen, collect).chain(),
            )
                .chain(),
        );
        Ok(Self {
            world,
            schedule,
            entities,
            generation: GENERATION.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
        })
    }

    /// Прогоняет системы мира: итоговые места и снимок.
    pub fn update(&mut self) {
        self.autoplay();
        self.puzzle_before();
        self.schedule.run(&mut self.world);
        self.puzzle_after();
        self.remember_moment();
    }

    /// Машина времени (Пв.1): снимок мира раз в секунду времени сцены.
    fn remember_moment(&mut self) {
        let now = self.world.resource::<SceneTime>().0;
        let Some(mut tm) = self.world.remove_resource::<time_machine::TimeMachine>() else {
            return;
        };
        if tm.due(now) {
            let shot = self.save();
            tm.push(now, shot);
        }
        self.world.insert_resource(tm);
    }

    /// Машина времени (Пв.1): вернуть мир на `seconds` секунд времени сцены назад.
    /// Дальше — новая ветка: то, что было после снимка, забывается.
    pub fn rewind(&mut self, seconds: f64) -> Result<String, String> {
        if seconds.is_nan() || seconds <= 0.0 {
            return Err("назад — на сколько секунд, больше нуля".into());
        }
        let now = self.world.resource::<SceneTime>().0;
        let mut tm = self
            .world
            .remove_resource::<time_machine::TimeMachine>()
            .ok_or("машина времени выключена")?;
        let reach = tm.reach(now);
        let shot = tm.take(now, seconds);
        self.world.insert_resource(tm);
        let Some((at, shot)) = shot else {
            return Err("мир ещё ничего не запомнил".into());
        };
        let notes = self.load(&shot)?;
        self.refresh();
        let mut text = format!("мир на {:.1} с назад (снимок с {at:.1} с сцены)", now - at);
        if seconds > reach + time_machine::EVERY {
            text += &format!("; дальше {reach:.0} с не помню");
        }
        for n in notes {
            text += &format!("\n{n}");
        }
        Ok(text)
    }

    /// Автопрохождение (Жн.20): бот уровня решает за игрока, что нажать на этом шаге.
    /// Только когда время сцены пошло вперёд: пересборка снимка на паузе бота не двигает.
    fn autoplay(&mut self) {
        let now = self.world.resource::<SceneTime>().0;
        let Some(mut bot) = self.world.remove_resource::<crate::bots::Bot>() else {
            return;
        };
        if bot.due(now)
            && let Some(input) = bot.think(self)
        {
            self.world.resource_mut::<GameInput>().0 = input;
        }
        self.world.insert_resource(bot);
    }

    /// Прогоняет системы мира в момент `seconds` от начала сцены: движение предметов,
    /// итоговые места и снимок.
    pub fn update_at(&mut self, seconds: f64) {
        self.world.resource_mut::<SceneTime>().0 = seconds;
        self.update();
    }

    /// Пересобирает снимок в то же время сцены, без шага (после команды консоли на
    /// паузе).
    pub fn refresh(&mut self) {
        let t = self.world.resource::<SceneTime>().0;
        self.update_at(t);
    }

    /// Сюжет сцены (папка `story/` проекта), если он есть: его состояние и начатый
    /// скриптом разговор (`story.talk`).
    pub fn story(&self) -> Option<reyvec_script::SharedStory> {
        self.world.resource::<ScriptRes>().scripts.story().cloned()
    }

    /// Собрана ли в сцене диалоговая система «Речь» (есть предметы с `speak`). Игра на одних
    /// диалогах сюжета (`talk`) её не грузит вовсе: два пути живут отдельно (решение 0027).
    pub fn speech_loaded(&self) -> bool {
        self.world
            .get_resource::<speak::DialogRes>()
            .is_some_and(|d| d.0.is_some())
    }

    /// Память игры (Жн.1): `progress`, `run` и `profile` скриптов.
    pub fn progress(&self) -> reyvec_script::SharedProgress {
        self.world
            .resource::<ScriptRes>()
            .scripts
            .progress()
            .clone()
    }

    /// Новый мир той же игры помнит то же, что `old` (одна общая память на все уровни).
    pub fn keep_progress_from(&mut self, old: &SceneWorld) {
        let host = old.progress();
        self.world
            .resource_mut::<ScriptRes>()
            .scripts
            .share_progress(host);
    }

    /// Новый мир того же проекта (сцену сохранили или открыли другую): сюжет идёт дальше
    /// с того же места — переменные, задания и начатый разговор берутся из `old`.
    /// Сюжет мог поменяться в файлах: состояние сверяется с ним ([`reyvec_story::Story::restore`]).
    pub fn keep_story_from(&mut self, old: &SceneWorld) {
        let (Some(new), Some(old)) = (self.story(), old.story()) else {
            return;
        };
        if std::sync::Arc::ptr_eq(&new, &old) {
            return;
        }
        let old = reyvec_script::lock_story(&old);
        let mut new = reyvec_script::lock_story(&new);
        match old.save().and_then(|text| new.story.restore(&text)) {
            Ok(mut state) => {
                // Разговор переходит целиком ниже, а не местом из сохранения.
                state.talk = None;
                new.state = state;
            }
            Err(e) => tracing::warn!("сюжет при смене мира: {e}"),
        }
        if old.busy() {
            new.continue_talk(&old);
        }
    }

    /// Снимок для рисования после последнего [`SceneWorld::update`].
    pub fn snapshot(&self) -> crate::WorldFrame {
        let mut scene = self.world.resource::<Snapshot>().0.clone();
        scene.entities = self.entities;
        scene.generation = self.generation;
        scene
    }

    /// События игры за последние шаги (то же, что `Scene::events` снимка, только без
    /// копии всего снимка): для частиц, когда мир шагает много шагов за кадр.
    pub fn events(&self) -> Vec<(u64, GameEvent)> {
        self.world
            .resource::<Events>()
            .list
            .iter()
            .copied()
            .collect()
    }

    /// Мир продолжает уже идущее время сцены: следующий [`SceneWorld::update_at`] шагает
    /// персонажа от момента `seconds`, а не от начала сцены. Время сцены тоже `seconds`:
    /// [`SceneWorld::refresh`] на паузе собирает снимок в этот момент, без шага.
    pub fn continue_from(&mut self, seconds: f64) {
        self.world.resource_mut::<SceneTime>().0 = seconds;
        self.world.resource_mut::<LastStep>().0 = seconds;
    }

    /// Ввод игрока для следующих [`SceneWorld::update_at`].
    pub fn set_input(&mut self, input: InputFrame) {
        self.world.resource_mut::<GameInput>().0 = input;
        if input.stamp() != 0 {
            self.world.resource_mut::<LastPress>().0 = input.stamp();
        }
    }

    /// Тела предметов: имя и спит ли (для проверок).
    #[cfg(test)]
    pub(crate) fn bodies_sleeping(&mut self) -> Vec<(String, bool)> {
        let mut q = self.world.query::<(&Name, &PhysBody)>();
        let list: Vec<(String, BodyId)> = q
            .iter(&self.world)
            .map(|(n, b)| (n.as_str().to_string(), b.id))
            .collect();
        let phys = self.world.resource::<PhysicsRes>();
        list.into_iter()
            .map(|(n, b)| (n, phys.physics.is_sleeping(b)))
            .collect()
    }

    /// Состояние персонажа игрока, если он есть.
    pub fn player_body(&mut self) -> Option<Body> {
        let mut q = self.world.query::<&Player>();
        q.iter(&self.world)
            .max_by_key(|p| p.controlled)
            .map(|p| p.body)
    }

    /// Ставит персонажа в состояние `body` (после сохранения файла сцены персонаж
    /// остаётся там, где был, и с той же скоростью).
    pub fn set_player_body(&mut self, body: Body) {
        let mut q = self.world.query::<(&mut Player, &mut Placement)>();
        if let Some((mut p, mut place)) = q.iter_mut(&mut self.world).find(|(p, _)| p.controlled) {
            p.body = body;
            place.at = body.pos;
            place.flip = body.facing < 0.0;
        }
    }

    /// Просьба перейти на другой уровень (Пр.2), если герой коснулся выхода или скрипт
    /// позвал `scene.travel`.
    pub fn travel(&self) -> Option<Arc<crate::Travel>> {
        self.world.resource::<signals::TravelWish>().0.clone()
    }

    /// Забыть просьбу о переходе: хозяин показал её и никуда не пошёл («Симуляция»
    /// редактора, Пр.6). Следующий вход в выход попросит заново.
    pub fn forget_travel(&mut self) {
        self.world.resource_mut::<signals::TravelWish>().0 = None;
    }

    /// Герой пришёл с другого уровня (Пр.2): появляется у предмета по имени `point` —
    /// посередине, а у зоны ногами на её нижнем крае. Нет такого предмета — остаётся на
    /// точке появления уровня, `false`. Герой встаёт туда на ближайшем шаге мира.
    pub fn arrive(&mut self, point: &str) -> bool {
        let mut q = self.world.query::<(Entity, &Name)>();
        let Some(e) = q
            .iter(&self.world)
            .find(|(_, n)| n.as_str() == point)
            .map(|(e, _)| e)
        else {
            return false;
        };
        self.world.resource_mut::<signals::Logic>().arrive = Some(e);
        true
    }

    /// Что герои несут на другой уровень (Пр.3): здоровье каждого и кто управляется.
    pub fn carry(&mut self) -> Carry {
        let mut q = self.world.query::<(Entity, &Player, Option<&Name>)>();
        let mut all: Vec<_> = q
            .iter(&self.world)
            .map(|(e, p, n)| {
                let hero = HeroCarry {
                    name: n.map(|n| n.as_str().to_owned()).unwrap_or_default(),
                    hp: p.health.hp,
                    controlled: p.controlled,
                };
                (e.index(), hero)
            })
            .collect();
        all.sort_by_key(|(i, _)| *i);
        Carry {
            heroes: all.into_iter().map(|(_, h)| h).collect(),
        }
    }

    /// Герои этого мира принимают принесённое с прошлого уровня (Пр.3). Героя находят
    /// по имени, а если имён нет или они другие — по порядку в файле. Здоровье — не
    /// больше своего наибольшего и не меньше 1; управляется тот, кто управлялся, если он
    /// здесь есть.
    pub fn set_carry(&mut self, carry: &Carry) {
        let mut q = self.world.query::<(Entity, &mut Player, Option<&Name>)>();
        let mut all: Vec<_> = q.iter_mut(&mut self.world).collect();
        all.sort_by_key(|(e, _, _)| e.index());
        let mut lead = None;
        for (k, (_, p, name)) in all.iter_mut().enumerate() {
            let name = name.map_or("", |n| n.as_str());
            let from = carry
                .heroes
                .iter()
                .find(|h| !h.name.is_empty() && h.name == name)
                .or_else(|| carry.heroes.get(k).filter(|_| carry.heroes.len() == 1));
            if let Some(h) = from {
                p.health.hp = h.hp.clamp(1, p.health.max.max(1));
                if h.controlled {
                    lead = Some(k);
                }
            }
        }
        if let Some(lead) = lead {
            for (k, (_, p, _)) in all.iter_mut().enumerate() {
                p.controlled = k == lead;
            }
        }
    }

    /// Все герои по порядку в файле (9.13б): тело и управляемый ли.
    pub fn heroes(&mut self) -> Vec<(Body, bool)> {
        let mut q = self.world.query::<(Entity, &Player)>();
        let mut all: Vec<_> = q
            .iter(&self.world)
            .map(|(e, p)| (e.index(), (p.body, p.controlled)))
            .collect();
        all.sort_by_key(|(i, _)| *i);
        all.into_iter().map(|(_, h)| h).collect()
    }

    /// Ставит героев в состояния `heroes` (после правки файла сцены все остаются там,
    /// где были, управляемый — тот же). Другое число героев — только управляемому
    /// его прежнее тело.
    pub fn set_heroes(&mut self, heroes: &[(Body, bool)]) {
        let mut q = self.world.query::<(Entity, &mut Player, &mut Placement)>();
        let mut all: Vec<_> = q.iter_mut(&mut self.world).collect();
        if all.len() != heroes.len() {
            drop(all);
            if let Some((body, _)) = heroes.iter().find(|(_, c)| *c) {
                self.set_player_body(*body);
            }
            return;
        }
        all.sort_by_key(|(e, _, _)| e.index());
        for ((_, p, place), (body, controlled)) in all.iter_mut().zip(heroes) {
            p.body = *body;
            p.controlled = *controlled;
            place.at = body.pos;
            place.flip = body.facing < 0.0;
        }
    }

    /// Команда консоли разработчика (6.11): что сделано или почему нельзя.
    pub fn debug(&mut self, command: &DebugCommand) -> Result<String, String> {
        match command {
            DebugCommand::Signals => return Ok(self.signals_text()),
            DebugCommand::Inspect(Some(name)) => return inspect::one(&mut self.world, name),
            DebugCommand::Inspect(None) => return Ok(inspect::all(&mut self.world, 16)),
            DebugCommand::Page(Some(id)) => return documents::follow(&self.world, id),
            DebugCommand::Page(None) => return documents::back(&self.world),
            &DebugCommand::Rewind(seconds) => return self.rewind(seconds),
            DebugCommand::Decisions => {
                let Some(story) = self.world.resource::<ScriptRes>().scripts.story().cloned()
                else {
                    return Err("в сцене нет сюжета".into());
                };
                let h = reyvec_script::lock_story(&story);
                let list = reyvec_story::traces::taken(&h.story, &h.state);
                return Ok(if list.is_empty() {
                    "решений ещё нет: ни одного выбора, все переменные как в начале".into()
                } else {
                    list.join("\n")
                });
            }
            DebugCommand::Bot(None) => {
                return match self.world.remove_resource::<crate::bots::Bot>() {
                    Some(_) => {
                        // Последнее нажатие бота не держится дальше.
                        self.world.resource_mut::<GameInput>().0 = Default::default();
                        Ok("управление снова у игрока".into())
                    }
                    None => Err("бот и так не ведёт героя".into()),
                };
            }
            &DebugCommand::Bot(Some((habit, seed))) => {
                let mut q = self.world.query::<&Player>();
                if q.iter(&self.world).next().is_none() {
                    return Err("в сцене нет героя".into());
                }
                self.world
                    .insert_resource(crate::bots::Bot::new(seed).with_habit(habit));
                return Ok(format!(
                    "героя ведёт бот «{}» (зерно {seed}); «бот выкл» — вернуть управление",
                    habit.name()
                ));
            }
            DebugCommand::Samples => {
                let names = self.world.resource::<PhysicsRes>().extra.spawners();
                return if names.is_empty() {
                    Err("в сцене нет образцов: предмет с body и spawn".into())
                } else {
                    Ok(format!("образцы: {}", names.join(", ")))
                };
            }
            DebugCommand::Spawn { name, at } => {
                let mut res = self.world.resource_mut::<PhysicsRes>();
                if !res.extra.spawners().contains(name) {
                    return Err(format!(
                        "нет образца «{name}» (список — «создать» без слов)"
                    ));
                }
                res.extra.request(name, *at, [0.0, 0.0]);
                return Ok(format!("«{name}» в ({:.2}, {:.2})", at[0], at[1]));
            }
            _ => {}
        }
        let mut q = self.world.query::<(&mut Player, &mut Placement)>();
        let Some((mut p, mut place)) = q.iter_mut(&mut self.world).find(|(p, _)| p.controlled)
        else {
            return Err("в сцене нет героя".into());
        };
        let text = match command {
            &DebugCommand::Teleport(at) => {
                let facing = p.body.facing;
                p.body = Body::new(at);
                p.body.facing = facing;
                format!("герой в ({:.2}, {:.2})", at[0], at[1])
            }
            &DebugCommand::Health(hp) => {
                let hp = hp.clamp(1, p.health.max);
                p.health.hp = hp;
                format!("здоровье {hp} из {}", p.health.max)
            }
            &DebugCommand::God(on) => {
                p.god = on.unwrap_or(!p.god);
                if p.god {
                    "бессмертие включено".into()
                } else {
                    "бессмертие выключено".into()
                }
            }
            DebugCommand::Respawn => {
                p.body = Body::new(p.spawn);
                p.health.restore();
                "герой в начале уровня".into()
            }
            DebugCommand::Signals
            | DebugCommand::Samples
            | DebugCommand::Spawn { .. }
            | DebugCommand::Bot(_)
            | DebugCommand::Inspect(_)
            | DebugCommand::Page(_)
            | DebugCommand::Rewind(_)
            | DebugCommand::Decisions => {
                unreachable!("ответ выше")
            }
            DebugCommand::Where => format!(
                "герой в ({:.2}, {:.2}), скорость ({:.2}, {:.2}), начало в ({:.2}, {:.2})",
                p.body.pos[0], p.body.pos[1], p.body.vel[0], p.body.vel[1], p.spawn[0], p.spawn[1]
            ),
        };
        place.at = p.body.pos;
        Ok(text)
    }

    /// Твёрдое сцены на последнем шаге и настройки героя (для проверок).
    #[cfg(test)]
    pub(crate) fn colliders(&mut self) -> (Vec<(Collider, Surface)>, Option<Tuning>) {
        let s = self.world.resource::<Solids>();
        let solids = s.0.iter().copied().zip(s.2.iter().cloned()).collect();
        let mut q = self.world.query::<&Player>();
        let tuning = q
            .iter(&self.world)
            .max_by_key(|p| p.controlled)
            .map(|p| p.tuning);
        (solids, tuning)
    }

    /// Манекены сцены (для проверок).
    #[cfg(test)]
    pub(crate) fn dummies(&mut self) -> Vec<Dummy> {
        // В порядке файла (сущности создаются по порядку).
        let mut q = self.world.query::<(Entity, &Target)>();
        let mut all: Vec<_> = q.iter(&self.world).collect();
        all.sort_by_key(|(e, _)| e.index());
        all.into_iter().map(|(_, t)| t.dummy.clone()).collect()
    }

    /// Мышь для физики (полигон, 6.13): захват телом и взрыв.
    pub fn set_pointer(&mut self, pointer: Pointer) {
        {
            let mut m = self.world.resource_mut::<blocks::BlockMouse>();
            m.at = pointer.at;
            m.held = pointer.held;
        }
        self.world
            .resource_mut::<PhysicsRes>()
            .extra
            .set_pointer(pointer);
    }

    /// Сколько сущностей в мире.
    pub fn entity_count(&self) -> usize {
        self.entities
    }

    /// Сам мир (для проверок и будущих систем логики).
    /// Оружие из таблицы предметов проекта (Пв.3): имя строки и название, по порядку строк.
    pub fn weapons(&self) -> Vec<(String, String)> {
        let items = self.world.resource::<live::Items>();
        let mut all: Vec<&reyvec_data::items::Item> =
            items.0.values().filter(|i| i.weapon.is_some()).collect();
        all.sort_by(|a, b| a.id.cmp(&b.id));
        all.into_iter()
            .map(|i| (i.id.clone(), i.name.clone()))
            .collect()
    }

    pub fn world_mut(&mut self) -> &mut World {
        &mut self.world
    }

    /// Сущность по имени предмета (первая найденная).
    pub fn find(&mut self, name: &str) -> Option<Entity> {
        let mut q = self.world.query::<(Entity, &Name)>();
        q.iter(&self.world)
            .find(|(_, n)| n.as_str() == name)
            .map(|(e, _)| e)
    }

    /// Свойства и метки предмета `name` из файла сцены (9.8).
    pub fn props(&mut self, name: &str) -> Option<Props> {
        let e = self.find(name)?;
        self.world.get::<Props>(e).cloned()
    }

    /// Последние сигналы предметов (9.9): номер шага, имя предмета и сигнал, от старых
    /// к новым (не больше 64).
    pub fn recent_signals(&mut self) -> Vec<(u64, String, crate::Signal)> {
        let list: Vec<_> = self
            .world
            .resource::<Logic>()
            .recent
            .iter()
            .copied()
            .collect();
        list.into_iter()
            .map(|(step, e, sig)| {
                let name = self
                    .world
                    .get::<Name>(e)
                    .map_or(String::new(), |n| n.as_str().to_owned());
                (step, name, sig)
            })
            .collect()
    }

    /// Последние сигналы для консоли (9.19): до 12 строк, свежие внизу.
    fn signals_text(&mut self) -> String {
        let list = self.recent_signals();
        if list.is_empty() {
            return "сигналов ещё не было".into();
        }
        let now = self.world.resource::<Events>().step;
        let start = list.len().saturating_sub(12);
        let lines: Vec<String> = list[start..]
            .iter()
            .map(|(step, name, sig)| {
                let ago = now.saturating_sub(*step) as f64 / 60.0;
                let who = if name.is_empty() {
                    "без имени"
                } else {
                    name
                };
                format!("{ago:.1} с назад: «{who}» — {}", sig.name())
            })
            .collect();
        lines.join("\n")
    }

    /// Дверь `name` (9.9): насколько открыта (0…1) и открывается ли.
    pub fn door(&mut self, name: &str) -> Option<Door> {
        let e = self.find(name)?;
        self.world.get::<Door>(e).copied()
    }

    /// Ящик листа на общей почте частей мира (шаг С.2): провода к объёму и другим листам
    /// и обратно.
    /// Лист в мире из частей (С.2): у него ящик на общей почте с объёмом и другими
    /// листами. Такой мир шагает вместе с другими потоками, и запись игры (Дт.2) его
    /// не повторяет.
    pub fn is_part(&self) -> bool {
        self.world.resource::<signals::Mail>().0.is_some()
    }

    pub fn set_mailbox(&mut self, mail: Option<crate::bridge::Mailbox>) {
        // Сюжет у мира один (С.2в): объём слышит и спрашивает сюжет листа.
        if let Some(m) = &mail {
            m.post.set_story(self.story());
        }
        self.world.resource_mut::<signals::Mail>().0 = mail;
    }

    /// Сделать с предметом `name` то же, что провод (`Open`, `Start`…): для проверок и
    /// консоли. `false` — предмета нет.
    pub fn wire(&mut self, name: &str, action: crate::WireAction) -> bool {
        let Some(e) = self.find(name) else {
            return false;
        };
        signals::apply(&mut self.world, e, action);
        true
    }

    /// Насос `name` (10.12) работает ли.
    pub fn pump_running(&mut self, name: &str) -> Option<bool> {
        let e = self.find(name)?;
        self.world.get::<water::Pump>(e).map(|p| p.run)
    }

    /// Кнопка `name` (9.9).
    pub fn button(&mut self, name: &str) -> Option<Button> {
        let e = self.find(name)?;
        self.world.get::<Button>(e).copied()
    }

    /// Переносит физическое тело предмета `name` в точку `at` и останавливает его.
    pub fn move_body(&mut self, name: &str, at: [f64; 2]) -> bool {
        let Some(id) = self
            .find(name)
            .and_then(|e| self.world.get::<PhysBody>(e))
            .map(|b| b.id)
        else {
            return false;
        };
        self.world
            .resource_mut::<PhysicsRes>()
            .physics
            .set_place(id, at, 0.0);
        true
    }

    /// Счётчик-замок `name` (9.11).
    pub fn counter(&mut self, name: &str) -> Option<Counter> {
        let e = self.find(name)?;
        self.world.get::<Counter>(e).copied()
    }

    /// Текущая ли контрольная точка `name` (9.11).
    pub fn checkpoint(&mut self, name: &str) -> Option<bool> {
        let e = self.find(name)?;
        self.world.get::<Checkpoint>(e).map(|c| c.current)
    }

    /// Герой из листов кадров (Дм.1в): какое движение показывает управляемый и кадр.
    pub fn hero_move(&mut self) -> Option<(String, u32)> {
        let mut q = self.world.query::<(&Player, &HeroSprite)>();
        q.iter(&self.world)
            .max_by_key(|(p, _)| p.controlled)
            .map(|(_, s)| (s.showing().to_owned(), s.frame()))
    }

    /// Где герой появится после гибели (9.11).
    pub fn player_spawn(&mut self) -> Option<[f64; 2]> {
        let mut q = self.world.query::<&Player>();
        q.iter(&self.world)
            .max_by_key(|p| p.controlled)
            .map(|p| p.spawn)
    }

    /// Спрятан ли предмет `name` (9.9).
    pub fn is_hidden(&mut self, name: &str) -> Option<bool> {
        let e = self.find(name)?;
        Some(self.world.get::<Hidden>(e).is_some())
    }

    /// Имена предметов с меткой `tag` (9.8), по порядку в файле.
    pub fn tagged(&mut self, tag: &str) -> Vec<String> {
        let mut q = self.world.query::<(&Name, &Props)>();
        let mut found: Vec<(u32, String)> = q
            .iter(&self.world)
            .filter(|(_, p)| p.has_tag(tag))
            .map(|(n, p)| (p.order, n.as_str().to_owned()))
            .collect();
        found.sort_by_key(|(o, _)| *o);
        found.into_iter().map(|(_, n)| n).collect()
    }
}

/// Папка `story/` проекта: рядом со сценой или в одной из папок выше (сцены обычно лежат
/// в `scenes/`, сюжет — в корне проекта).
/// Папка `data/` проекта: рядом со сценой или до трёх папок выше, с файлами `.ron`.
pub(crate) fn find_data_dir(scene_dir: &std::path::Path) -> Option<std::path::PathBuf> {
    scene_dir
        .ancestors()
        .take(4)
        .map(|d| d.join("data"))
        .find(|d| {
            std::fs::read_dir(d).is_ok_and(|mut it| {
                it.any(|e| e.is_ok_and(|e| reyvec_data::is_table_file(&e.path())))
            })
        })
}

pub(crate) fn find_story_dir(scene_dir: &std::path::Path) -> Option<std::path::PathBuf> {
    scene_dir
        .ancestors()
        .take(4)
        .map(|d| d.join("story"))
        .find(|d| {
            d.join(reyvec_story::ext::VARS_FILE).is_file()
                || d.join(reyvec_story::ext::OLD_VARS_FILE).is_file()
                || d.join("dialogs").is_dir()
        })
}
