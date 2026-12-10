//! Лист в объёме (шаг С.3, `docs/world-merge.md`): то, что объём 3D пересекает плоскостью
//! листа, становится для мира листа полом, стенами и телами.
//!
//! Физика объёма и мир листа шагают каждый в своём потоке. Между ними — [`SheetLink`]:
//! физика объёма кладёт в него сечение ([`reyvec_game::physics3d::SectionPiece`]):
//! неподвижное один раз (и заново, когда неподвижный мир поменялся), тела — каждый свой
//! шаг. Мир листа на каждом своём шаге берёт последнее и добавляет к твёрдому сцены
//! ([`sheet_solids`]): герой, враги и тела 2D видят его так же, как плитки уровня.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use reyvec_frame::Sheet;
use reyvec_game::physics3d::SectionPiece;

use super::*;

/// Номера поверхностей из сечения объёма: ниже номеров тел физики листа.
pub(super) const SHEET_IDS: u64 = reyvec_frame::SECTION_IDS.start;

#[derive(Default)]
struct LinkState {
    sheet: Sheet,
    /// Номер места листа: растёт, когда связь переходит на другой лист (С.7г).
    place: u64,
    /// Для какого места нарезано неподвижное.
    still_place: u64,
    /// Неподвижное и его номер: новый номер — сечение нарезано заново.
    still: Arc<Vec<SectionPiece>>,
    still_gen: u64,
    /// Тела объёма на последнем шаге его физики.
    moving: Arc<Vec<SectionPiece>>,
    /// Прямоугольники героев листа (единицы листа) на последнем шаге листа: в объёме они
    /// стоят пластинами (С.3в).
    heroes: Vec<Aabb>,
    /// Толчки героев: кусок тела объёма и скорость вдоль листа (единицы в секунду), по
    /// одному на шаг листа.
    pushes: Vec<(u64, f64)>,
}

/// Что лист отдаёт объёму за шаги с прошлого раза (С.3в).
#[derive(Default)]
pub struct SheetInput {
    pub heroes: Vec<Aabb>,
    pub pushes: Vec<(u64, f64)>,
}

/// Связь листа и объёма: общая у мира листа и физики объёма.
#[derive(Clone, Default)]
pub struct SheetLink(Arc<Mutex<LinkState>>);

impl SheetLink {
    /// Связь для листа `sheet`.
    pub fn new(sheet: Sheet) -> Self {
        Self(Arc::new(Mutex::new(LinkState {
            sheet,
            ..LinkState::default()
        })))
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, LinkState> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Где лист стоит в объёме.
    pub fn sheet(&self) -> Sheet {
        self.lock().sheet.clone()
    }

    /// Связь переходит на другой лист уровня (С.7г): герой ушёл на него. Старое сечение
    /// забыто; новое объём нарежет на своём ближайшем проходе ([`Self::ready`]).
    pub fn move_to(&self, sheet: Sheet) {
        let mut s = self.lock();
        s.sheet = sheet;
        s.place += 1;
        s.still = Arc::default();
        s.still_gen += 1;
        s.moving = Arc::default();
        s.heroes.clear();
        s.pushes.clear();
    }

    /// Номер места листа: другой — связь перешла на другой лист.
    pub fn place(&self) -> u64 {
        self.lock().place
    }

    /// Неподвижное нарезано для нынешнего места листа.
    pub fn ready(&self) -> bool {
        let s = self.lock();
        s.still_place == s.place
    }

    /// Сколько кусков в сечении: неподвижных и от тел объёма (для следа автопроверок).
    pub fn pieces(&self) -> (usize, usize) {
        let s = self.lock();
        (s.still.len(), s.moving.len())
    }

    /// Новое сечение неподвижного мира объёма для места листа номер `place`. Если связь
    /// уже ушла на другой лист, сечение опоздало и не берётся.
    pub fn set_still(&self, place: u64, pieces: Vec<SectionPiece>) {
        let mut s = self.lock();
        if place != s.place {
            return;
        }
        s.still = Arc::new(pieces);
        s.still_gen += 1;
        s.still_place = place;
    }

    /// Сечение тел объёма на этот шаг.
    pub fn set_moving(&self, pieces: Vec<SectionPiece>) {
        self.lock().moving = Arc::new(pieces);
    }

    /// Герои листа на этом шаге.
    pub fn set_heroes(&self, heroes: Vec<Aabb>) {
        self.lock().heroes = heroes;
    }

    /// Герой толкает кусок тела объёма `key` со скоростью `speed` вдоль листа.
    pub fn push(&self, key: u64, speed: f64) {
        self.lock().pushes.push((key, speed));
    }

    /// Для объёма: где герои и накопленные толчки (толчки забираются).
    pub fn take_input(&self) -> SheetInput {
        let mut s = self.lock();
        SheetInput {
            heroes: s.heroes.clone(),
            pushes: std::mem::take(&mut s.pushes),
        }
    }

    fn read(&self) -> (u64, Arc<Vec<SectionPiece>>, Arc<Vec<SectionPiece>>) {
        let s = self.lock();
        (s.still_gen, s.still.clone(), s.moving.clone())
    }
}

/// Сторона листа в мире листа: связь и то, что из неё уже собрано.
#[derive(Resource, Default)]
pub(super) struct SheetRes {
    pub(super) link: Option<SheetLink>,
    /// Номер собранного неподвижного и его поверхности.
    still_gen: u64,
    still: Vec<Surface>,
    /// Где был каждый кусок тела на прошлом шаге: на сколько сдвинулся (везёт стоящего).
    last: HashMap<u64, [f64; 2]>,
}

impl SheetRes {
    pub(super) fn new(link: Option<SheetLink>) -> Self {
        Self {
            link,
            ..Self::default()
        }
    }
}

fn surface(p: &SectionPiece) -> Surface {
    Surface::placed(SHEET_IDS + p.key, p.shape.clone(), p.at, 0.0)
}

/// Сечение объёма — в твёрдое сцены, после её собственного ([`gather_solids`]).
pub(super) fn sheet_solids(mut res: ResMut<SheetRes>, mut solids: ResMut<Solids>) {
    let res = &mut *res;
    let Some(link) = &res.link else {
        return;
    };
    let (version, still, moving) = link.read();
    if version != res.still_gen {
        res.still_gen = version;
        res.still = still.iter().map(surface).collect();
    }
    let mut add = |s: Surface, dynamic: bool| {
        solids.0.push(Collider {
            aabb: s.aabb,
            oneway: false,
            id: s.id,
            moved: s.moved,
            slope: 0.0,
        });
        solids.1.push(dynamic);
        solids.2.push(s);
    };
    for s in &res.still {
        add(s.clone(), false);
    }
    let mut last = HashMap::with_capacity(moving.len());
    for p in moving.iter() {
        let mut s = surface(p);
        // Тело объёма толкается, как тело листа: упёршийся герой идёт с ним (С.3в).
        s.pushable = p.pushable;
        if let Some(before) = res.last.get(&p.key) {
            s.moved = [p.at[0] - before[0], p.at[1] - before[1]];
        }
        last.insert(p.key, p.at);
        add(s, true);
    }
    res.last = last;
}

/// Толчки героев по кускам тел объёма уходят объёму (С.3в), а где герои — ему же: там
/// они стоят пластинами. Идёт сразу после шага героев ([`play`]).
pub(super) fn sheet_pushes(
    res: Res<SheetRes>,
    mut phys: ResMut<PhysicsRes>,
    players: Query<&Player>,
) {
    let Some(link) = &res.link else {
        return;
    };
    phys.pushes.retain(|&(id, speed)| {
        if (SHEET_IDS..PLATFORM_IDS).contains(&id) {
            link.push(id - SHEET_IDS, speed);
            false
        } else {
            true
        }
    });
    link.set_heroes(players.iter().map(|p| p.body.bounds(&p.tuning)).collect());
}

impl SceneWorld {
    /// Лист стоит в объёме (С.3): сечение объёма из `link` — твёрдое этого мира. `None` —
    /// мир сам по себе, как плоская сцена.
    pub fn set_sheet_link(&mut self, link: Option<SheetLink>) {
        self.world.insert_resource(SheetRes::new(link));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::space_physics::SpacePhysics;
    use crate::{ShapeCache, WorldFile};
    use std::path::Path;

    /// Уровень-пример `scenes/worlds/sheet-floor.rlevel`: мир листа и физика объёма,
    /// связанные, как их связывает [`crate::Game`].
    fn example() -> (SceneWorld, SpacePhysics) {
        let (w, p, _) = example_linked();
        (w, p)
    }

    fn example_linked() -> (SceneWorld, SpacePhysics, SheetLink) {
        level("sheet-floor.rlevel")
    }

    /// Уровень `file` из `scenes/worlds`: его первый лист и объём, связанные.
    fn level(file: &str) -> (SceneWorld, SpacePhysics, SheetLink) {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scenes/worlds");
        let text = std::fs::read_to_string(dir.join(file)).unwrap();
        let level = WorldFile::parse_in(&text, Some(&dir)).unwrap();
        let space_path = level.space_path().unwrap();
        let space_text = std::fs::read_to_string(&space_path).unwrap();
        let space = reyvec_space::SpaceScene::parse_in(&space_text, space_path.parent()).unwrap();
        let entry = &level.sheets[0];
        let link = SheetLink::new(entry.sheet());
        let mut physics = SpacePhysics::build(&space).unwrap();
        physics.set_sheet(Some(link.clone()));
        let path = level.path_of(&entry.file);
        let file =
            crate::SceneFile::parse_in(&std::fs::read_to_string(&path).unwrap(), path.parent())
                .unwrap();
        let mut world = SceneWorld::new(
            &file,
            &mut reyvec_vector::ShapeLibrary::new(0.001),
            &mut ShapeCache::new(),
        )
        .unwrap();
        world.set_sheet_link(Some(link.clone()));
        (world, physics, link)
    }

    /// Середина куска тела объёма, ближайшего к точке листа `near`.
    fn body_at(link: &SheetLink, near: [f64; 2]) -> [f64; 2] {
        let (_, _, moving) = link.read();
        let d = |p: &SectionPiece| (p.at[0] - near[0]).hypot(p.at[1] - near[1]);
        moving
            .iter()
            .min_by(|a, b| d(a).total_cmp(&d(b)))
            .expect("тел в сечении нет")
            .at
    }

    /// Шагает оба мира `seconds` секунд от `t`, как два потока, шаг в шаг.
    fn run(w: &mut SceneWorld, p: &mut SpacePhysics, mut t: f64, seconds: f64) -> f64 {
        for _ in 0..(seconds * 60.0).round() as usize {
            t += 1.0 / 60.0;
            p.advance(1.0 / 60.0);
            w.update_at(t);
        }
        t
    }

    fn stand(w: &mut SceneWorld, p: &mut SpacePhysics, t: &mut f64, at: [f64; 2]) -> [f64; 2] {
        w.set_player_body(reyvec_game::Body::new(at));
        *t = run(w, p, *t, 1.5);
        let b = w.player_body().unwrap();
        assert!(b.on_ground, "герой из {at:?} не стоит: {:?}", b.pos);
        b.pos
    }

    #[test]
    fn the_hero_of_the_sheet_stands_on_the_volume() {
        let (mut w, mut p) = example();
        let mut t = run(&mut w, &mut p, 0.0, 0.1);
        // Пол объёма (y = 0): ноги героя ростом 0,28 — на нуле.
        let at = stand(&mut w, &mut p, &mut t, [0.0, 0.3]);
        assert!((at[1] - 0.14).abs() < 0.005, "пол: {at:?}");
        // Ступени 0,5 м и 1 м: на листе 0,125 и 0,25.
        let at = stand(&mut w, &mut p, &mut t, [0.75, 0.6]);
        assert!((at[1] - 0.14 - 0.125).abs() < 0.005, "ступень 1: {at:?}");
        let at = stand(&mut w, &mut p, &mut t, [1.125, 0.9]);
        assert!((at[1] - 0.14 - 0.25).abs() < 0.005, "ступень 2: {at:?}");
        // Холм — шар радиусом 2 м серединой на 1 м под полом: верх на 1 м.
        let at = stand(&mut w, &mut p, &mut t, [2.125, 0.8]);
        assert!((at[1] - 0.14 - 0.25).abs() < 0.01, "холм: {at:?}");
        // Горка — плита под 15°: середина её верха на 0,755 м (0,189), ноги чуть выше.
        let at = stand(&mut w, &mut p, &mut t, [-1.25, 0.6]);
        let feet = at[1] - 0.14;
        assert!(feet > 0.185 && feet < 0.215, "горка: {at:?}");
        // Коробка за листом его не пересекает: на её месте герой падает на пол.
        let at = stand(&mut w, &mut p, &mut t, [0.0, 0.7]);
        assert!(at[1] < 0.15, "коробка за листом держит: {at:?}");
    }

    /// С.7: дорожка с поворотом (`scenes/worlds/corner.rlevel`). Герой стоит на полу и
    /// ступенях по обе стороны сгиба, проходит сгиб бегом и упирается в стену за углом;
    /// коробка на продолжении первой части дорожки ему не мешает.
    #[test]
    fn the_hero_runs_round_the_corner() {
        let (mut w, mut p, _) = level("corner.rlevel");
        let mut t = run(&mut w, &mut p, 0.0, 0.1);
        // До угла: пол и ступень 0,5 м (отметка 0,75).
        let at = stand(&mut w, &mut p, &mut t, [0.0, 0.3]);
        assert!((at[1] - 0.14).abs() < 0.005, "пол до угла: {at:?}");
        let at = stand(&mut w, &mut p, &mut t, [0.75, 0.6]);
        assert!(
            (at[1] - 0.14 - 0.125).abs() < 0.005,
            "ступень до угла: {at:?}"
        );
        // За углом: пол, ступень на отметке 3,0.
        let at = stand(&mut w, &mut p, &mut t, [2.4, 0.3]);
        assert!((at[1] - 0.14).abs() < 0.005, "пол за углом: {at:?}");
        let at = stand(&mut w, &mut p, &mut t, [3.0, 0.6]);
        assert!(
            (at[1] - 0.14 - 0.125).abs() < 0.005,
            "ступень за углом: {at:?}"
        );
        // Коробка «мимо» была бы на отметке 2,875–3,125 высотой 0,5: её нет — над
        // ступенью за углом герой падает на ступень, а не встаёт на коробку.
        let at = stand(&mut w, &mut p, &mut t, [3.0, 1.0]);
        assert!(at[1] < 0.3, "коробка мимо листа держит героя: {at:?}");
        // Бегом через сгиб: с отметки 1,5 вправо — до бока ступени за углом (2,875).
        stand(&mut w, &mut p, &mut t, [1.5, 0.3]);
        w.set_input(reyvec_game::InputFrame::new(
            &[reyvec_game::Action::Right],
            &[],
        ));
        t = run(&mut w, &mut p, t, 1.5);
        let b = w.player_body().unwrap();
        assert!(
            (b.pos[0] - (2.875 - 0.07)).abs() < 0.01,
            "герой не прошёл сгиб до ступени: {:?}",
            b.pos
        );
        // С отметки 3,5 вправо — до стены в конце (отметка 5,0, толщина 0,4 м).
        w.set_input(reyvec_game::InputFrame::new(&[], &[]));
        stand(&mut w, &mut p, &mut t, [3.5, 0.3]);
        w.set_input(reyvec_game::InputFrame::new(
            &[reyvec_game::Action::Right],
            &[],
        ));
        run(&mut w, &mut p, t, 1.5);
        let b = w.player_body().unwrap();
        assert!(
            (b.pos[0] - (4.95 - 0.07)).abs() < 0.01,
            "герой не упёрся в стену за углом: {:?}",
            b.pos
        );
    }

    /// Лист номер `k` уровня `level` — мир со своим ящиком на почте `post` и связью.
    fn sheet_world(
        level: &WorldFile,
        k: usize,
        post: &std::sync::Arc<crate::bridge::Post>,
        link: &SheetLink,
    ) -> SceneWorld {
        let entry = &level.sheets[k];
        let path = level.path_of(&entry.file);
        let file =
            crate::SceneFile::parse_in(&std::fs::read_to_string(&path).unwrap(), path.parent())
                .unwrap();
        let mut world = SceneWorld::new(
            &file,
            &mut reyvec_vector::ShapeLibrary::new(0.001),
            &mut ShapeCache::new(),
        )
        .unwrap();
        world.set_mailbox(Some(crate::bridge::Mailbox::new(&entry.name, post.clone())));
        world.set_sheet_link(Some(link.clone()));
        world
    }

    /// С.7г: две дорожки с дверью (`scenes/worlds/two-paths.rlevel`). Герой первой дорожки
    /// доходит до двери — на почте письмо `Enter` второму листу. Связь переходит на
    /// второй лист, его мир забирает письмо: герой стоит у двери «вход» на полу объёма
    /// (сечение уже по второму листу) и дверь обратно его тут же не уносит. Отойдя и
    /// вернувшись в дверь, герой просится обратно.
    #[test]
    fn the_hero_walks_through_a_door_to_another_sheet() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scenes/worlds");
        let text = std::fs::read_to_string(dir.join("two-paths.rlevel")).unwrap();
        let level = WorldFile::parse_in(&text, Some(&dir)).unwrap();
        let space_path = level.space_path().unwrap();
        let space_text = std::fs::read_to_string(&space_path).unwrap();
        let space = reyvec_space::SpaceScene::parse_in(&space_text, space_path.parent()).unwrap();
        let link = SheetLink::new(level.sheets[0].sheet());
        let mut p = SpacePhysics::build(&space).unwrap();
        p.set_sheet(Some(link.clone()));
        let post = std::sync::Arc::new(crate::bridge::Post::default());
        let names = ["вглубь"];

        let mut a = sheet_world(&level, 0, &post, &link);
        let mut t = run(&mut a, &mut p, 0.0, 0.1);
        stand(&mut a, &mut p, &mut t, [1.4, 0.3]);
        assert_eq!(post.entered(&names), None, "до двери герой не дошёл");
        a.set_input(reyvec_game::InputFrame::new(
            &[reyvec_game::Action::Right],
            &[],
        ));
        t = run(&mut a, &mut p, t, 0.5);
        assert_eq!(
            post.entered(&names),
            Some(0),
            "дверь не позвала на второй лист"
        );

        // Переход: связь — на второй лист, объём режет сечение заново.
        link.move_to(level.sheets[1].sheet());
        assert!(!link.ready());
        p.follow_sheet();
        assert!(link.ready());
        let mut b = sheet_world(&level, 1, &post, &link);
        t = run(&mut b, &mut p, t, 1.0);
        let at = b.player_body().unwrap();
        assert!(at.on_ground, "герой у входа не стоит: {:?}", at.pos);
        assert!(
            (at.pos[0] - 0.3).abs() < 0.01 && (at.pos[1] - 0.14).abs() < 0.005,
            "герой не у двери «вход»: {:?}",
            at.pos
        );
        assert_eq!(
            post.entered(&["дорожка"]),
            None,
            "дверь унесла героя обратно"
        );
        // Ступень за углом объёма (4 м вглубь) — на втором листе на отметке 1,0.
        let at = stand(&mut b, &mut p, &mut t, [1.0, 0.6]);
        assert!((at[1] - 0.14 - 0.125).abs() < 0.005, "ступень: {at:?}");
        // Назад в дверь: теперь она зовёт на первый лист.
        b.set_input(reyvec_game::InputFrame::new(
            &[reyvec_game::Action::Left],
            &[],
        ));
        stand(&mut b, &mut p, &mut t, [0.7, 0.3]);
        run(&mut b, &mut p, t, 0.5);
        assert_eq!(post.entered(&["дорожка"]), Some(0), "дверь обратно молчит");
    }

    /// Дверь ловит и героя в прыжке. Так бежит оконная проверка двери в CI
    /// (`scripts/ci/door-check.sh`): вправо и прыжок каждые полсекунды, чтобы взять
    /// ступень. Зона двери ловит середину героя; пока зона была высотой с саму дверь
    /// (0,4), герой, оказавшийся над ней в прыжке, пробегал мимо — проверка мигала,
    /// смотря на какой миг прыжка приходилась дверь. Здесь перебраны все сдвиги прыжков
    /// с шагом 0,02 с.
    #[test]
    fn a_jumping_hero_still_enters_the_door() {
        use reyvec_game::{Action, InputFrame};
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scenes/worlds");
        let text = std::fs::read_to_string(dir.join("two-paths.rlevel")).unwrap();
        let level = WorldFile::parse_in(&text, Some(&dir)).unwrap();
        let space_path = level.space_path().unwrap();
        let space_text = std::fs::read_to_string(&space_path).unwrap();
        let space = reyvec_space::SpaceScene::parse_in(&space_text, space_path.parent()).unwrap();
        let mut missed = Vec::new();
        for k in 0..25 {
            let phase = k as f64 * 0.02;
            let link = SheetLink::new(level.sheets[0].sheet());
            let mut p = SpacePhysics::build(&space).unwrap();
            p.set_sheet(Some(link.clone()));
            let post = std::sync::Arc::new(crate::bridge::Post::default());
            let mut a = sheet_world(&level, 0, &post, &link);
            let mut t = run(&mut a, &mut p, 0.0, 0.1);
            stand(&mut a, &mut p, &mut t, [0.0, 0.3]);
            a.set_input(InputFrame::new(&[Action::Right], &[]));
            t = run(&mut a, &mut p, t, phase);
            let mut entered = false;
            for _ in 0..8 {
                a.set_input(InputFrame::new(&[Action::Right], &[Action::Jump]));
                t = run(&mut a, &mut p, t, 1.0 / 60.0);
                a.set_input(InputFrame::new(&[Action::Right, Action::Jump], &[]));
                t = run(&mut a, &mut p, t, 0.3 - 1.0 / 60.0);
                a.set_input(InputFrame::new(&[Action::Right], &[]));
                t = run(&mut a, &mut p, t, 0.2);
                if post.entered(&["вглубь"]).is_some() {
                    entered = true;
                    break;
                }
            }
            if !entered {
                missed.push((phase, a.player_body().unwrap().pos));
            }
        }
        assert!(
            missed.is_empty(),
            "герой пробежал мимо двери (сдвиг прыжков, где он оказался): {missed:?}"
        );
    }

    #[test]
    fn the_walls_of_the_volume_stop_the_hero() {
        let (mut w, mut p) = example();
        let mut t = run(&mut w, &mut p, 0.0, 0.1);
        stand(&mut w, &mut p, &mut t, [0.3, 0.3]);
        // Бежит вправо, в бок первой ступени (x = 2,25 м = 0,5625): упирается.
        w.set_input(reyvec_game::InputFrame::new(
            &[reyvec_game::Action::Right],
            &[],
        ));
        run(&mut w, &mut p, t, 1.0);
        let b = w.player_body().unwrap();
        assert!(
            (b.pos[0] - (0.5625 - 0.07)).abs() < 0.01,
            "герой не упёрся в ступень: {:?}",
            b.pos
        );
    }

    #[test]
    fn bodies_of_the_volume_fall_and_carry_their_section() {
        let (mut w, mut p) = example();
        let mut t = run(&mut w, &mut p, 0.0, 3.0);
        // Ящик 0,8 м упал на пол у x = −1 м: верх на 0,8 м = 0,2 единицы.
        let at = stand(&mut w, &mut p, &mut t, [-0.25, 0.6]);
        assert!((at[1] - 0.14 - 0.2).abs() < 0.01, "на ящике: {at:?}");
        let ground = w.player_body().unwrap().ground().unwrap();
        assert!(ground >= SHEET_IDS, "стоит не на сечении объёма");
    }

    #[test]
    fn the_hero_pushes_a_box_of_the_volume() {
        let (mut w, mut p, link) = example_linked();
        let mut t = run(&mut w, &mut p, 0.0, 3.0);
        stand(&mut w, &mut p, &mut t, [0.0, 0.3]);
        let before = body_at(&link, [-0.25, 0.1]);
        // Ящик (−0,35…−0,15) слева от героя: бежит влево и толкает его.
        w.set_input(reyvec_game::InputFrame::new(
            &[reyvec_game::Action::Left],
            &[],
        ));
        run(&mut w, &mut p, t, 1.0);
        let after = body_at(&link, before);
        eprintln!("ящик: {before:?} → {after:?}");
        assert!(
            after[0] < before[0] - 0.05,
            "ящик не поехал: {before:?} → {after:?}"
        );
        let hero = w.player_body().unwrap().pos;
        assert!(hero[0] < -0.0, "герой стоит: {hero:?}");
    }

    #[test]
    fn a_box_of_the_volume_falls_on_the_hero() {
        let (mut w, mut p, link) = example_linked();
        // Герой под ящиком, который падает с 3 м: ящик ложится ему на голову.
        w.set_player_body(reyvec_game::Body::new([-0.25, 0.15]));
        let t = run(&mut w, &mut p, 0.0, 3.0);
        let b = w.player_body().unwrap();
        let crate_at = body_at(&link, [-0.25, 0.4]);
        eprintln!("герой {:?}, ящик {crate_at:?}", b.pos);
        assert!(
            (b.pos[1] - 0.14).abs() < 0.01,
            "герой не на полу: {:?}",
            b.pos
        );
        // Низ ящика (0,1 от середины) — на макушке героя (0,28), с зазором пластины.
        assert!(
            (crate_at[1] - 0.1 - 0.28 - 0.02).abs() < 0.01,
            "ящик не на голове: {crate_at:?}"
        );
        // Герой уходит — ящик падает на пол.
        w.set_input(reyvec_game::InputFrame::new(
            &[reyvec_game::Action::Right],
            &[],
        ));
        let t = run(&mut w, &mut p, t, 0.5);
        w.set_input(reyvec_game::InputFrame::default());
        run(&mut w, &mut p, t, 1.5);
        let crate_at = body_at(&link, crate_at);
        assert!(crate_at[1] < 0.12, "ящик не упал: {crate_at:?}");
    }
}
