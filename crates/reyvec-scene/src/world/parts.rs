//! Части мира сцены: компоненты предметов, ресурсы шага и постоянные.

use super::*;

/// Место сущности относительно родителя.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    pub at: [f64; 2],
    /// Глубина: складывается с родительской, больше — ближе к зрителю (рисуется поверх).
    pub depth: f64,
    /// Поворот, градусы против часовой стрелки.
    pub angle: f64,
    pub scale: f64,
    /// Отбрасывает тень; `None` — как у родителя.
    pub shadow: Option<bool>,
    pub opacity: f32,
    /// Отражено слева направо (персонаж смотрит влево, 6.1).
    pub flip: bool,
    /// Вспышка от попадания (6.5): от 0 до 1, фигуры сущности и её детей белеют.
    pub flash: f32,
}

impl Placement {
    /// Без сдвига, поворота и изменений.
    pub const IDENTITY: Self = Self {
        at: [0.0, 0.0],
        depth: 0.0,
        angle: 0.0,
        scale: 1.0,
        shadow: None,
        opacity: 1.0,
        flip: false,
        flash: 0.0,
    };
}

/// Итоговое место сущности в сцене (считает система `propagate`).
#[derive(Component, Clone, Copy, Debug, PartialEq)]
#[require(PlaceMemo)]
pub struct GlobalPlacement {
    pub affine: Affine,
    pub depth: f64,
    /// Итоговый размер (произведение размеров предков).
    pub scale: f64,
    pub shadow: bool,
    pub opacity: f32,
    /// Группа слоя: ближайший предок (или сама сущность), у которого тень или прозрачность
    /// заданы явно. Фигуры разных групп не сливаются в один слой: два небольших слоя
    /// дешевле одного на всю сцену (узкое место света 3).
    pub group: u64,
    /// Вспышка: наибольшая у сущности и её предков.
    pub flash: f32,
    /// Сущность или её предок двигается или меняется по ходу игры (метка [`Dynamic`]).
    pub dynamic: bool,
    /// Сущность или её предок спрятан проводом или свойством `hidden` (9.9): не виден
    /// и не твёрдый.
    pub hidden: bool,
    /// Дальность (Дм.8ж): своя [`Parallax`] или ближайшего предка с ней, иначе `[1, 1]`.
    pub parallax: [f32; 2],
}

/// Метки, с которыми итоговое место сущности посчитано в прошлый раз (`propagate`).
/// Место не считается заново, если не поменялись ни своё место (`Placement`, по меткам
/// изменения ECS), ни место родителя, ни сам родитель, ни эти метки: те же входы дают
/// то же место до бита. 2 000 спящих ящиков — это 2 000 поворотов и умножений матриц
/// дважды за шаг, которые иначе считались бы впустую.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct PlaceMemo(pub(crate) Option<PlaceFlags>);

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct PlaceFlags {
    pub(crate) root: bool,
    pub(crate) dynamic: bool,
    pub(crate) hidden: bool,
    pub(crate) parallax: Option<[f32; 2]>,
}

/// Дальность предмета с детьми (Дм.8ж, поле `parallax`): какую долю движения камеры он
/// повторяет. В снимке перед его фигурами стоит `SceneItem::Parallax`.
#[derive(Component, Clone, Copy, Debug)]
pub struct Parallax(pub [f32; 2]);

/// Метка: предмет спрятан (9.9) — вместе с детьми не виден, не твёрдый и не ранит.
#[derive(Component, Clone, Copy, Debug, Default)]
pub struct Hidden;

/// Метка: сущность (с детьми) двигается или меняется по ходу игры — герой, тела физики,
/// скрипты, движения, мишени, обломки. В снимке её фигуры стоят между
/// `SceneItem::BeginDynamic` и `EndDynamic`: объёмный вид не запекает их в поле уровня.
#[derive(Component, Clone, Copy, Debug, Default)]
pub struct Dynamic;

impl GlobalPlacement {
    pub(super) const ROOT: Self = Self {
        affine: Affine::IDENTITY,
        depth: 0.0,
        scale: 1.0,
        shadow: false,
        opacity: 1.0,
        group: 0,
        flash: 0.0,
        dynamic: false,
        hidden: false,
        parallax: [1.0, 1.0],
    };

    pub(super) fn then(&self, p: &Placement, me: Entity, dynamic: bool, hidden: bool) -> Self {
        let hidden = self.hidden || hidden;
        let own = p.shadow.is_some() || p.opacity < 1.0;
        Self {
            affine: self.affine
                * Affine::translate((p.at[0], p.at[1]))
                * Affine::rotate(p.angle.to_radians())
                * Affine::scale_non_uniform(if p.flip { -p.scale } else { p.scale }, p.scale),
            depth: self.depth + p.depth,
            scale: self.scale * p.scale,
            shadow: p.shadow.unwrap_or(self.shadow),
            opacity: if hidden {
                0.0
            } else {
                self.opacity * p.opacity
            },
            group: if own { me.to_bits() } else { self.group },
            flash: self.flash.max(p.flash),
            dynamic: self.dynamic || dynamic,
            hidden,
            parallax: self.parallax,
        }
    }

    pub(super) fn point(&self, p: [f32; 2]) -> [f32; 2] {
        let q = self.affine * reyvec_vector::Point::new(f64::from(p[0]), f64::from(p[1]));
        [q.x as f32, q.y as f32]
    }
}

/// Векторная фигура: форма из библиотеки и цвет. `order` — порядок в файле. У
/// перетекающей фигуры Motif (5.5) ещё и то, как она перетекает.
#[derive(Component, Clone, Debug)]
pub struct VectorShape {
    pub id: ShapeId,
    pub tint: Color,
    pub order: u32,
    pub morph: Option<MorphTrack>,
}

/// Рисунок SVG (5.5): готовый список кадра в координатах рисунка.
#[derive(Component, Clone, Debug)]
pub struct SvgPicture {
    pub drawing: Arc<SvgDrawing>,
    pub order: u32,
}

/// Источник света в координатах своей сущности.
#[derive(Component, Clone, Copy, Debug)]
pub struct LightSource {
    pub light: SceneLight,
    pub order: u32,
}

/// Эффект из библиотеки (Эф.3б) в координатах своей сущности: прямоугольник с
/// серединой в её начале.
#[derive(Component, Clone, Debug)]
pub struct FlatFx {
    pub file: Arc<reyvec_frame::FlatEffectFile>,
    pub order: u32,
}

/// SDF-объект в координатах своей сущности.
#[derive(Component, Clone, Debug)]
pub struct SdfShape {
    pub object: SceneObject,
    pub order: u32,
}

/// Движение предмета (5.3): от исходного места `base` в момент времени сцены.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct Motion {
    pub base: Placement,
    /// Градусов в секунду.
    pub spin: f64,
    /// Размах (градусы) и период (секунды) качания.
    pub swing: Option<(f64, f64)>,
    /// Сдвиг и период покачивания.
    pub bob: Option<([f64; 2], f64)>,
}

impl Motion {
    /// Место в момент `t` секунд.
    pub fn at(&self, t: f64) -> Placement {
        let wave = |period: f64| (std::f64::consts::TAU * t / period).sin();
        let mut p = self.base;
        p.angle += self.spin * t;
        if let Some((angle, period)) = self.swing {
            p.angle += angle * wave(period);
        }
        if let Some((by, period)) = self.bob {
            let k = wave(period);
            p.at[0] += by[0] * k;
            p.at[1] += by[1] * k;
        }
        p
    }
}

/// Твёрдое (6.1) с серединой в месте сущности. Без `form` — прямоугольник с
/// половинами сторон `half` (склон, если `slope`); с `form` — настоящая форма фигуры
/// (9.3), которая поворачивается и растягивается вместе с сущностью.
#[derive(Component, Clone, Debug)]
pub struct Solid {
    pub half: [f64; 2],
    /// Платформа: держит только сверху (6.2).
    pub oneway: bool,
    /// Середина и поворот на прошлом шаге: по ним видно, что предмет едет (6.2).
    pub last: Option<([f64; 2], f64)>,
    /// Склон (6.4): подъём слева направо, 0 — не склон ([`Collider::slope`]).
    pub slope: f64,
    /// Форма фигуры (9.3).
    pub form: Option<std::sync::Arc<reyvec_game::Form>>,
    /// Собранная форма и растяжение, при котором она собрана.
    pub built: Option<([f64; 2], reyvec_game::SharedShape)>,
    /// Собранный прямоугольник или склон без своей формы: тот же, пока размер прежний.
    pub rect_shape: Option<reyvec_game::space::ShapeMemo>,
    /// Слой и маска столкновений (9.6а); ставит сборка мира по предмету.
    pub layer: Option<(u32, u32)>,
}

impl Solid {
    /// Прямоугольник (или склон) без своей формы.
    pub fn rect(half: [f64; 2], oneway: bool, slope: f64) -> Self {
        Self {
            half,
            oneway,
            last: None,
            slope,
            form: None,
            built: None,
            rect_shape: None,
            layer: None,
        }
    }
}

/// Персонаж игрока (6.1): настройки, состояние и место появления; удар (6.5).
/// Команда консоли разработчика для мира сцены (6.11). Попадает и в запись игры (Дт.2).
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum DebugCommand {
    /// Поставить героя в точку сцены.
    Teleport([f64; 2]),
    /// Задать здоровье (от 1 до наибольшего).
    Health(u32),
    /// Включить, выключить (`None` — переключить) бессмертие.
    God(Option<bool>),
    /// Вернуть героя в начало с полным здоровьем.
    Respawn,
    /// Где герой и с какой скоростью.
    Where,
    /// Последние сигналы предметов (9.19).
    Signals,
    /// Тело образца выброса (предмета с `body` и `spawn`, как `scene.spawn` в скрипте) в
    /// точку сцены: проверить ловушку или полку, не правя уровень.
    Spawn { name: String, at: [f64; 2] },
    /// Какие образцы есть в сцене.
    Samples,
    /// Отдать управление боту с привычкой и зерном (Пв.2); `None` — вернуть игроку.
    Bot(Option<(crate::bots::Habit, u64)>),
    /// Инспектор мира (Пв.5): что с предметом и почему; `None` — сводка мира.
    Inspect(Option<String>),
    /// Какие решения игрок уже принял (Сц.3): выбранные варианты и переменные сюжета,
    /// которые уже не такие, как в начале.
    Decisions,
    /// Страница документа (Ин.1): `Some(id)` — по ссылке открытой страницы, `None` —
    /// «Назад». Кнопки экрана `open_page(id)` и `page_back()`.
    Page(Option<String>),
    /// Машина времени (Пв.1): вернуть мир на столько секунд времени сцены назад.
    Rewind(f64),
}

#[derive(Component, Clone, Debug, PartialEq)]
pub struct Player {
    pub tuning: Tuning,
    pub body: Body,
    pub spawn: [f64; 2],
    pub attack: AttackTuning,
    pub fighter: Fighter,
    /// Сколько попаданий по целям.
    pub hits: u32,
    /// Анимация из костей (6.8).
    pub anim: Animator,
    /// Здоровье (6.10б).
    pub health: Health,
    /// Бессмертие из консоли разработчика: враги не ранят.
    pub god: bool,
    /// Слой и маска столкновений (9.6а).
    pub layer: (u32, u32),
    /// Управляемый (9.13б): ввод игрока идёт ему, камера и скрипты следят за ним.
    /// Остальные герои стоят, но падают, их толкают и ранят.
    pub controlled: bool,
    /// Ключи (Дм.4): подобранные на этом уровне, ещё не потраченные на двери.
    pub keys: u32,
    /// Закрытые умения (Жн.3): открываются записью в памяти игры.
    pub locked: Vec<String>,
    /// Как ходит (Жн.14).
    pub view: crate::HeroView,
    /// Герой по щелчку: точки пути, которые ещё не пройдены, и «Место», которое надо
    /// сделать, когда дойдёт.
    pub path: Vec<[f64; 2]>,
    pub goal_spot: Option<Entity>,
    /// Уворот (Жн.16): рывок делает неуязвимым.
    pub dodge: bool,
    /// Куда шёл в последний раз (вид сверху): туда и бьёт без мыши и без цели рядом.
    pub look: [f64; 2],
    /// Скорость снаряда оружия (Жн.16); 0 — бьёт вблизи.
    pub shot: f64,
    /// Оружие, которое надо взять из таблицы предметов (с начала уровня).
    pub arm: Option<String>,
    /// Какое оружие в руках (строка таблицы) и удар героя без оружия: правка таблицы
    /// на лету (Иг.3) пересчитывает удар от него.
    pub held: Option<(String, reyvec_game::combat::AttackTuning)>,
    /// Способность просит рывок (Иг.2): в следующем шаге он будет, даже если умение
    /// рывка закрыто.
    pub force_dash: bool,
}

impl Player {
    /// Взял оружие (Жн.16): урон, длина удара, выстрел; с Иг.3 — замах, удар, возврат,
    /// отброс и стоп-кадр из строки таблицы. Считается от удара без оружия.
    pub(crate) fn take_weapon(&mut self, id: &str, w: reyvec_data::items::Weapon) {
        let bare = self.held.as_ref().map_or(self.attack, |(_, a)| *a);
        self.attack = armed(bare, &w);
        self.shot = w.shot;
        self.held = Some((id.to_owned(), bare));
    }
}

/// Удар героя с оружием: заданное в строке заменяет, пустое (0) остаётся как было.
pub(crate) fn armed(
    bare: reyvec_game::combat::AttackTuning,
    w: &reyvec_data::items::Weapon,
) -> reyvec_game::combat::AttackTuning {
    let mut a = bare;
    let put = |to: &mut f64, v: f64| {
        if v > 0.0 {
            *to = v;
        }
    };
    if w.damage > 0 {
        a.damage = w.damage;
    }
    put(&mut a.reach[0], w.reach);
    put(&mut a.windup, w.windup);
    put(&mut a.active, w.active);
    put(&mut a.recover, w.recover);
    put(&mut a.knockback[0], w.knockback[0]);
    put(&mut a.knockback[1], w.knockback[1]);
    if let Some(t) = w.hit_stop {
        a.hit_stop = t;
    }
    a
}

/// Предмет со скриптом (6.9): его таблица `me` в скрипте, прямоугольник касания героя
/// и место из файла. У манекена скрипт задаёт бег и прыжок, у других предметов — место
/// и видимость.
#[derive(Component)]
pub struct Scripted {
    /// Поведения предмета по порядку (ЛА.2), не пусто.
    pub(super) actors: Vec<reyvec_script::Actor>,
    /// Номер поведения в списке уровня у каждого из `actors`: место в сохранении.
    pub(super) slots: Vec<usize>,
    /// Сколько поведений в уровне.
    pub(super) behaviours: usize,
    pub(super) touch: [f64; 2],
    /// Прозрачность из файла (скрытый скриптом — 0).
    pub(super) opacity: f32,
    /// Уже подобран: событие «подобрал» один раз, пока скрипт не сбросит `collected`.
    pub(super) collected: bool,
    /// Касался ли героя и был ли герой в зоне на прошлом шаге (для `on_touch`,
    /// `on_enter`, `on_leave`, 9.10).
    pub(super) touching: bool,
    pub(super) inside: bool,
    /// Путь врага к месту `go_x`, `go_y` (Дм.2).
    pub(super) walker: reyvec_game::nav::Walker,
}

/// Прямоугольник касания предмета в его координатах (середина и половины сторон): по
/// нему ранит `damage`, если скрипт включит его на ходу (9.10).
#[derive(Component, Clone, Copy, Debug)]
pub(super) struct TouchArea(pub(super) [f64; 2], pub(super) [f64; 2]);

/// Все скрипты мира и счётчик шагов до проверки файлов на правку.
#[derive(Resource)]
pub(super) struct ScriptRes {
    pub(super) scripts: reyvec_script::Scripts,
    pub(super) until_check: u32,
    /// Время скриптов за шаг, мс (сглаженное, 9.20).
    pub(super) step_ms: f64,
    /// Последние сработавшие узлы `.rlogic` с шагом логики (Ил.3), пока включён след.
    pub(super) node_log: std::collections::VecDeque<(u64, reyvec_script::NodeHit)>,
}

/// Как часто проверять файлы скриптов на правку: раз в столько шагов логики (0,25 с).
pub(super) const SCRIPT_CHECK_STEPS: u32 = 15;

/// Кость героя (6.8): какая и её место из файла (поза добавляется к нему).
#[derive(Component, Clone, Copy, Debug)]
pub struct BoneOf {
    /// Чья кость (9.13б: героев бывает несколько).
    pub owner: Entity,
    /// Номер кости в позах героя ([`reyvec_game::Rig::bones`]).
    pub bone: usize,
    pub base: Placement,
}

/// Манекен (6.5) и прозрачность его предмета из файла (разбитый не виден).
#[derive(Component, Clone, Debug, PartialEq)]
pub struct Target {
    pub dummy: Dummy,
    pub opacity: f32,
    /// Цвет обломков, когда разбит (6.10): цвет самой большой фигуры.
    pub color: Color,
    /// Урон герою от касания (6.10б).
    pub contact: u32,
    /// Слой и маска столкновений (9.6а).
    pub layer: (u32, u32),
    /// Кукла, которой оседает разбитый (9.6г); без неё — обломки.
    pub ragdoll: Option<Ragdoll>,
    /// Хозяин уровня (Дм.8): его здоровье — большой полоской (`Scene::boss`).
    pub boss: bool,
}

/// Зона (9.6б): прямоугольник вокруг места предмета, поле сил в нём и кто из героев
/// внутри (для «вошёл / вышел»).
#[derive(Component, Clone, Debug)]
pub struct Zone {
    pub half: [f64; 2],
    pub field: reyvec_game::physics::Field,
    /// Номер по порядку в файле.
    pub index: u32,
    pub inside: Vec<u64>,
}

impl Zone {
    pub fn area(&self, g: &GlobalPlacement) -> Aabb {
        let c = g.affine.translation();
        Aabb::around([c.x, c.y], self.half)
    }
}

/// Поле сил, в котором точка `at` (зоны складываются: ветер — суммой, тяжесть —
/// произведением, магнит — суммой).
pub(super) fn field_at<'a>(
    zones: impl IntoIterator<Item = (&'a Zone, &'a GlobalPlacement)>,
    at: [f64; 2],
) -> reyvec_game::physics::Field {
    let mut f = reyvec_game::physics::Field::default();
    for (z, g) in zones {
        if z.area(g).contains(at) {
            f.wind[0] += z.field.wind[0];
            f.wind[1] += z.field.wind[1];
            f.gravity *= z.field.gravity;
            f.magnet += z.field.magnet;
        }
    }
    f
}

/// Физическое тело предмета (6.10).
#[derive(Component, Clone, Copy, Debug)]
pub struct PhysBody {
    pub id: BodyId,
}

/// Обломок разбитого врага: заранее созданная сущность с квадратом, тело физики и
/// сколько ему ещё лежать.
pub(super) struct Piece {
    pub(super) entity: Entity,
    pub(super) body: Option<BodyId>,
    pub(super) left: f64,
}

/// Разбит враг: где, его размер, цвет и куда били.
pub(super) struct Break {
    pub(super) at: [f64; 2],
    pub(super) size: [f64; 2],
    pub(super) color: Color,
    pub(super) dir: f64,
    /// Кукла (9.6г): её части, смотрел ли враг влево, сколько ей лежать.
    pub(super) doll: Option<(Ragdoll, bool, f64)>,
}

impl Break {
    /// Разбит враг `t`, били в сторону `dir`.
    pub(super) fn of(t: &Target, dir: f64) -> Self {
        Self {
            at: t.dummy.body.pos,
            size: t.dummy.tuning.size,
            color: t.color,
            dir,
            doll: t
                .ragdoll
                .clone()
                .map(|d| (d, t.dummy.body.facing < 0.0, t.dummy.respawn)),
        }
    }
}

/// Физика сцены (6.10).
#[derive(Resource)]
pub(super) struct PhysicsRes {
    pub(super) physics: Physics,
    /// Тела предметов (без обломков) по порядку: для героя они платформы.
    pub(super) bodies: Vec<BodyId>,
    /// Тела как поверхности для героя и врагов после прошлого шага физики (9.2).
    pub(super) surfaces: Vec<reyvec_game::Surface>,
    /// Кого толкнули герои на этом шаге: номер поверхности тела и желаемая скорость.
    pub(super) pushes: Vec<(u64, f64)>,
    /// Кто на чём стоит на этом шаге (9.4): герои и враги давят весом на тела и мягкие
    /// тела под ногами.
    pub(super) presses: Vec<Press>,
    /// Сколько шагать физике (пишет `play`: время шага без стоп-кадра).
    pub(super) dt: f64,
    /// Длина последнего шага логики, за который сдвинулись поверхности (для скорости
    /// препятствий частиц, 9.5).
    pub(super) step_dt: f64,
    pub(super) breaks: Vec<Break>,
    pub(super) pieces: Vec<Piece>,
    pub(super) seed: u64,
    /// Полигон (6.13): сочленения, мягкие тела, выброс тел, мышь.
    pub(super) extra: phys::Extra,
    /// Когда тело последний раз стучало (номер шага, 9.6): дребезг не звучит очередью.
    pub(super) knocks: std::collections::HashMap<reyvec_game::physics::Toucher, u64>,
    /// Лежащие куклы разбитых врагов (9.6г).
    pub(super) fallen: Vec<ragdoll::Fallen>,
    /// Руки героев (9.6в) по номеру героя.
    pub(super) hands: std::collections::HashMap<u64, reyvec_game::physics::Hands>,
    /// Герои нажали «взять» на этом шаге (со стрелкой вниз — положить).
    pub(super) grab: Option<bool>,
    /// Тела, которые герои подняли или взялись тянуть в этом шаге (сигнал `Taken`, 9.14).
    pub(super) taken: Vec<BodyId>,
}

/// Невидимая заранее созданная копия предмета с `spawn`: место для выброшенного тела.
#[derive(Component, Clone, Copy, Debug, Default)]
pub(super) struct SpawnSlot;

/// Места выброшенных тел (не тела предметов, не герой и не фигуры обломков).
pub(super) type SlotPlaces<'w, 's> = Query<
    'w,
    's,
    &'static mut Placement,
    (
        With<SpawnSlot>,
        Without<PhysBody>,
        Without<Player>,
        Without<VectorShape>,
    ),
>;

/// Сколько обломков от одного разбитого врага и сколько всего в запасе.
pub(super) const PIECES_PER_BREAK: usize = 10;
pub(super) const PIECES: usize = 40;
/// Сколько лежат обломки и сколько из этого времени гаснут, секунды.
pub(super) const PIECE_LIFE: f64 = 3.0;
pub(super) const PIECE_FADE: f64 = 0.6;
/// Насколько шире прямоугольник героя для касания врага и как отбрасывает раненого.
pub(super) const CONTACT_REACH: f64 = 0.02;
pub(super) const HURT_PUSH: [f64; 2] = [2.2, 2.0];
/// Номера платформ из физических тел для героя (не пересекаются с номерами сущностей).
pub(super) const PLATFORM_IDS: u64 = 1 << 62;
/// Номера поверхностей мягких тел для героя (9.4): выше номеров тел.
pub(super) const SOFT_IDS: u64 = PLATFORM_IDS + (1 << 56);

/// Персонаж стоит на теле или мягком теле: номер опоры, полоса по низу его
/// прямоугольника и с какой скоростью он на неё упал (0 — уже стоял).
pub(super) struct Press {
    pub(super) ground: u64,
    pub(super) feet: Aabb,
    pub(super) fall: f64,
}

impl Press {
    /// Опора персонажа, если это тело физики или мягкое тело.
    pub(super) fn of(body: &Body, tuning: &reyvec_game::Tuning, fall: f64) -> Option<Self> {
        let ground = body
            .ground()
            .filter(|g| body.on_ground && *g >= PLATFORM_IDS)?;
        let b = body.bounds(tuning);
        Some(Self {
            ground,
            feet: Aabb {
                min: [b.min[0], b.min[1] - 0.005],
                max: [b.max[0], b.min[1] + 0.005],
            },
            fall,
        })
    }
}

/// Масса героя для толкания тел (плотность 1 на площадь героя ростом 0,28).
pub(super) const HERO_MASS: f64 = 0.04;

/// Фигура взмаха удара: видна только в фазе удара героя.
#[derive(Component, Clone, Copy, Debug, Default)]
pub struct Strike;

/// Бой на этот шаг: стоп-кадр и тряска камеры.
#[derive(Resource, Default)]
pub(super) struct Combat {
    /// Сколько ещё длится стоп-кадр, секунды.
    pub(super) hit_stop: f64,
    /// Тряска: сколько осталось, полная длительность и размах.
    pub(super) shake_left: f64,
    pub(super) shake_time: f64,
    pub(super) shake: f64,
}

/// События игры (6.6): номер шага логики и что случилось, за последние шаги.
#[derive(Resource, Default)]
pub(super) struct Events {
    pub(super) step: u64,
    pub(super) list: std::collections::VecDeque<(u64, GameEvent)>,
}

/// Файлы звука, которые просили скрипты (Зв.1): папка сцены и полные пути по порядку
/// первой просьбы. Номер в списке — то, что несёт [`GameEvent::Sound`].
#[derive(Resource, Default)]
pub(super) struct SoundFiles {
    pub(super) dir: Option<std::path::PathBuf>,
    pub(super) list: Arc<Vec<String>>,
}

impl SoundFiles {
    /// Номер файла `name` (путь от папки сцены) в списке; новый — в конец.
    pub(super) fn index(&mut self, name: &str) -> u32 {
        let path = reyvec_files::path_of(self.dir.as_deref(), name)
            .to_string_lossy()
            .into_owned();
        let at = match self.list.iter().position(|p| *p == path) {
            Some(i) => i,
            None => {
                Arc::make_mut(&mut self.list).push(path);
                self.list.len() - 1
            }
        };
        at as u32
    }
}

/// Музыка уровня (Зв.3): полный путь файла; её задаёт файл сцены и меняет скрипт
/// (`scene.music`).
#[derive(Resource, Default)]
pub(super) struct Music(pub(super) Option<Arc<str>>);

/// Акустика уровня (Зф.1): из файла сцены (`file`) и, если скрипт сменил её
/// (`scene.acoustics`), его выбор (`script`).
#[derive(Resource, Default)]
pub(super) struct LevelAcoustics {
    pub(super) file: reyvec_frame::Acoustics,
    pub(super) script: Option<reyvec_frame::Acoustics>,
    /// Там, где сейчас уши героя (Зф.2): под водой, в зоне или как у уровня.
    pub(super) here: reyvec_frame::Acoustics,
}

impl LevelAcoustics {
    /// Акустика уровня без зон: выбор скрипта или файл.
    pub(super) fn now(&self) -> reyvec_frame::Acoustics {
        self.script.unwrap_or(self.file)
    }
}

/// Сколько шагов логики события лежат в снимке.
pub(super) const EVENT_STEPS: u64 = 16;

/// Нажатия, пришедшие во время стоп-кадра: персонаж получит их на первом шаге после
/// него, иначе короткое нажатие в стоп-кадре потерялось бы.
#[derive(Resource, Default, Clone, Copy)]
pub(super) struct Pending {
    pub(super) jump: bool,
    pub(super) dash: bool,
    pub(super) attack: bool,
    /// Удар нажат мышью «к курсору»: куда бить (6.12).
    pub(super) attack_at: Option<[f64; 2]>,
    /// «Взять» (9.6в) и было ли нажато со стрелкой вниз (положить, а не бросить).
    pub(super) grab: bool,
    pub(super) grab_down: bool,
    /// «Сменить героя» (9.13б).
    pub(super) switch: bool,
}

/// Твёрдое сцены в её координатах (собирается после расчёта мест): описанные
/// прямоугольники (для частиц и показа), для каждого — двигается ли он (метка
/// [`Dynamic`] у него или предка), и настоящие формы для мира столкновений (9.3).
#[derive(Resource, Default)]
pub(super) struct Solids(
    pub(super) Vec<Collider>,
    pub(super) Vec<bool>,
    pub(super) Vec<Surface>,
);

/// Ввод игрока на этот шаг логики.
#[derive(Resource, Default, Clone, Copy)]
pub(super) struct GameInput(pub(super) InputFrame);

/// Последнее нажатие, взятое логикой (для замера задержки, 6.3).
#[derive(Resource, Default)]
pub(super) struct LastPress(pub(super) u64);

/// Время сцены на прошлом шаге: от него считается, сколько шагать персонажу. Новый мир
/// начинает с нуля (время сцены с начала).
#[derive(Resource)]
pub(super) struct LastStep(pub(super) f64);

/// Имена предметов, чьи сигналы слушает сюжет (9.14): `start_on` и `on` целей заданий.
#[derive(Resource, Default)]
pub(super) struct StoryEars(pub(super) std::collections::HashSet<String>);

/// Время сцены прошлого шага сюжета (паузы карточек «Подождать», Сю.7).
#[derive(Resource)]
pub(super) struct StoryClock(pub(super) f64);

/// Насколько ниже места появления персонаж считается упавшим из уровня.
pub(super) const FALL_OUT: f64 = 5.0;
/// Самый длинный шаг персонажа; если времени прошло больше, шагов делается несколько.
pub(super) const PLAYER_STEP: f64 = 1.0 / 60.0;

/// Время сцены, секунды (движение считается от него).
#[derive(Resource, Clone, Copy, Debug, Default)]
pub struct SceneTime(pub f64);

/// Фон и общий свет сцены, свои действия игры (9.13в).
#[derive(Resource, Clone, Debug)]
pub(super) struct Settings {
    pub(super) background: Background,
    pub(super) ambient: [f32; 3],
    pub(super) actions: Arc<Vec<crate::GameActionDesc>>,
    /// Имена действий для скриптов: свои, потом встроенные.
    pub(super) action_names: Vec<String>,
}

/// Последний снимок для рисования.
#[derive(Resource, Default)]
pub(super) struct Snapshot(pub(super) crate::WorldFrame);
