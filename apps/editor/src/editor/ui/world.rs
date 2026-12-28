//! «Мир» (К.2д, `docs/editor-growth.md`): уровень 2D и вид на 3D-уровень и модель.
//!
//! Код «Мира» — здесь (`level.rs`, `shape.rs`), его состояние — [`World`] (поле
//! `EditorUi::world`). Каркасу (`ui.rs`) остаются рамка окна, полосы, вкладки, панели и
//! диалоги; в «Мир» он заходит через методы отсюда: панели (`hierarchy`, `inspector`,
//! `shape_tree`…), окно сцены (`scene_view`), клавиши (`world_keys`), выбор (`select`,
//! `selection`, `scene_changed`, `structure_changed`). Этим же пользуется «Логика».

pub(crate) mod level;
pub(crate) mod matter2d;
pub(crate) mod module_look;
pub(crate) mod modules;
pub(crate) mod notes;
pub(crate) mod record;
pub(crate) mod role3d;
pub(crate) mod shape;
pub(crate) mod walk_tool;

use super::*;

/// Состояние «Мира» (К.2д2): что выбрано на уровне и в модели, ручки, камера окна
/// сцены, дерево, поиск, лампы и глина. Каркас его не трогает — только код `world/`
/// и связка вкладок в `ui.rs`.
pub(crate) struct World {
    pub(in crate::editor::ui) selected: Option<Vec<usize>>,
    pub(in crate::editor::ui) open: HashSet<Vec<usize>>,
    /// Инструменты и ручки окна сцены.
    pub(in crate::editor::ui) vp: Viewport,
    /// Имя предмета, которое сейчас печатают в инспекторе.
    pub(in crate::editor::ui) name_edit: Option<(Vec<usize>, String)>,
    /// Закреплённые предметы: мышью в сцене их не выбрать и не сдвинуть.
    pub(in crate::editor::ui) locked: HashSet<Vec<usize>>,
    /// Поиск в иерархии.
    pub(in crate::editor::ui) search: String,
    /// «Логика»: в иерархии только предметы с логикой (ЛК.3).
    pub(in crate::editor::ui) only_logic: bool,
    /// Открыто окно модулей «Что добавим в уровень?» (Ил.11а).
    /// Идёт запись пути мышью (Ил.8).
    pub(in crate::editor::ui) recording: Option<record::Rec>,
    /// Пары «Соединить?», от которых отказались (Ил.12): откуда, куда.
    pub(in crate::editor::ui) pair_skip: Vec<(Vec<usize>, Vec<usize>)>,
    pub(in crate::editor::ui) modules_open: bool,
    /// Окно модулей уровня 3D открыто.
    pub(in crate::editor::ui) modules3_open: bool,
    /// Переименование в строке иерархии (F2): путь и текст.
    pub(in crate::editor::ui) renaming: Option<(Vec<usize>, String)>,
    /// Предмет, который тянут в иерархии.
    pub(in crate::editor::ui) dragging: Option<Vec<usize>>,
    /// Куда бросят предмет, который тянут в иерархии.
    pub(in crate::editor::ui) drop_target: Option<(Vec<usize>, Drop)>,
    /// Режим просмотра, метки и закладки камеры.
    pub(in crate::editor::ui) ov: Overlay,
    /// Ещё выбранные, кроме главного (Ctrl+щелчок в иерархии, Shift+щелчок в сцене).
    pub(in crate::editor::ui) more: Vec<Vec<usize>>,
    /// Инспектор закреплён на этом предмете: выбор других его не меняет.
    pub(in crate::editor::ui) pinned: Option<Vec<usize>>,
    /// Линейка: откуда и докуда (точки сцены).
    pub(in crate::editor::ui) ruler: Option<([f64; 2], [f64; 2])>,
    /// Что тянут инструментом «Пол» (Жн.21).
    pub(in crate::editor::ui) walk_drag: Option<walk_tool::Drag>,
    /// Выбранная часть модели во «Формах» (путь в дереве частей).
    pub(in crate::editor::ui) shape_selected: Vec<usize>,
    /// Скопированная деталь модели или предмет сцены 3D (текст из файла).
    pub(in crate::editor::ui) shape_clipboard: Option<String>,
    /// Ещё выбранные предметы 3D-уровня, кроме главного (Ур.2: Ctrl или Shift + щелчок,
    /// рамка). Только предметы верхнего уровня.
    pub(in crate::editor::ui) shape_more: Vec<Vec<usize>>,
    /// Рамку выбора тянут в окне 3D-уровня: где нажали (Ур.2).
    pub(in crate::editor::ui) shape_marquee: Option<Pos2>,
    /// Привязки ручек (Ур.4): сетка сдвига и шаг поворота, как полоса привязок Unreal.
    pub(in crate::editor::ui) snap: Snap,
    /// Скорость полёта камеры (Ур.5): колесо с зажатой правой кнопкой, как в Unreal.
    pub(in crate::editor::ui) fly_speed: f32,
    /// Режим показа 3D (Ур.8): обычный, без света, только свет, нормали.
    pub(in crate::editor::ui) view: reyvec_gpu::SpaceView,
    /// Поиск в иерархии 3D-уровня или модели (Ур.3).
    pub(in crate::editor::ui) shape_search: String,
    /// Как новая деталь из палитры складывается с выбранной.
    pub(in crate::editor::ui) shape_combine: shape_edit::Combine,
    /// Свёрнутые части в дереве модели.
    pub(in crate::editor::ui) shape_closed: HashSet<Vec<usize>>,
    /// Закреплённые части модели: их не правят и не выбирают на подставке.
    pub(in crate::editor::ui) shape_locked: HashSet<Vec<usize>>,
    /// Тянут стрелку детали на подставке (М.4).
    pub(in crate::editor::ui) gizmo_drag: Option<GizmoDrag>,
    /// Что делают ручки детали: двигать, повернуть, размер.
    pub(in crate::editor::ui) gizmo_mode: GizmoMode,
    /// Окно контура выдавливания и выточки (М.5).
    pub(in crate::editor::ui) contour: ContourUi,
    /// Карточка «Ручки модели» (М.6).
    pub(in crate::editor::ui) params: ParamsUi,
    /// Имя предмета сцены 3D в поле правки (скобка предмета, текст), М.8.
    pub(in crate::editor::ui) object_name: Option<(usize, String)>,
    /// Деталь под правой кнопкой: для неё меню на подставке.
    pub(in crate::editor::ui) shape_menu: Option<Vec<usize>>,
    /// Лампы, материалы и новые предметы сцены 3D (М.8б).
    pub(in crate::editor::ui) space: space::SceneUi,
    /// Точки крепления модели (Фб.4).
    pub(in crate::editor::ui) sockets: super::sockets::SocketUi,
    /// Пятна и дырки на предметах уровня 3D (Пд.3).
    pub(in crate::editor::ui) stains: super::stains::StainUi,
    /// Состояния модели во «Формах» (Пд.6).
    pub(in crate::editor::ui) model_states: super::model_states::StatesUi,
    /// Лепка глины (М.9б).
    pub(in crate::editor::ui) clay: clay::ClayUi,
    /// Земля кистями в уровне 3D (Ур.10).
    pub(in crate::editor::ui) terrain: super::terrain::TerrainUi,
    /// Растительность кистью в уровне 3D (Ур.11).
    pub(in crate::editor::ui) foliage: super::foliage::FoliageUi,
    /// Стройка: уровень из блоков по клеткам (Кб.3).
    pub(in crate::editor::ui) build: super::build::BuildUi,
    /// Четыре вида уровня 3D (Ур.9).
    pub(in crate::editor::ui) ortho: super::ortho::OrthoUi,
    /// Сплайны в уровне 3D (Ур.12).
    pub(in crate::editor::ui) spline: super::spline::SplineUi,
    /// Заметки на карте уровня (тред «режим бога»).
    pub(in crate::editor::ui) notes: notes::NotesUi,
}

impl World {
    pub(crate) fn new() -> Self {
        Self {
            selected: None,
            open: HashSet::new(),
            vp: Viewport::default(),
            name_edit: None,
            locked: HashSet::new(),
            search: String::new(),
            only_logic: false,
            recording: None,
            pair_skip: Vec::new(),
            modules_open: false,
            modules3_open: false,
            renaming: None,
            dragging: None,
            drop_target: None,
            ov: Overlay::default(),
            more: Vec::new(),
            pinned: None,
            ruler: None,
            walk_drag: None,
            shape_selected: Vec::new(),
            shape_clipboard: None,
            shape_search: String::new(),
            fly_speed: 1.0,
            view: reyvec_gpu::SpaceView::Lit,
            snap: Snap::default(),
            shape_more: Vec::new(),
            shape_marquee: None,
            shape_combine: shape_edit::Combine::Add,
            shape_closed: HashSet::new(),
            shape_locked: HashSet::new(),
            gizmo_drag: None,
            gizmo_mode: GizmoMode::Move,
            contour: ContourUi::default(),
            params: ParamsUi::default(),
            object_name: None,
            shape_menu: None,
            space: space::SceneUi::default(),
            sockets: super::sockets::SocketUi::default(),
            stains: Default::default(),
            model_states: Default::default(),
            clay: clay::ClayUi::default(),
            terrain: super::terrain::TerrainUi::default(),
            foliage: super::foliage::FoliageUi::default(),
            build: super::build::BuildUi::default(),
            ortho: super::ortho::OrthoUi::default(),
            spline: super::spline::SplineUi::default(),
            notes: notes::NotesUi::default(),
        }
    }
}

/// Привязки ручек в окне модели и уровня (Ур.4). Включённая привязка действует всегда,
/// Ctrl на время протяжки переключает её наоборот.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::editor::ui) struct Snap {
    pub(in crate::editor::ui) grid_on: bool,
    /// Шаг сетки сдвига, м (0 — свой у модели и уровня: 1 см и 25 см).
    pub(in crate::editor::ui) grid: f64,
    pub(in crate::editor::ui) angle_on: bool,
    /// Шаг поворота, градусы.
    pub(in crate::editor::ui) angle: f64,
    pub(in crate::editor::ui) size_on: bool,
    /// Шаг размера, доля (0.05 — 5 %).
    pub(in crate::editor::ui) size: f64,
    /// Стрелки сдвига по осям самой детали, а не родителя (Ур.4, «свои оси»).
    pub(in crate::editor::ui) local: bool,
    /// Предмет уровня при сдвиге по X и Z садится на то, что под ним (Ур.4).
    pub(in crate::editor::ui) surface: bool,
}

impl Default for Snap {
    fn default() -> Self {
        Self {
            grid_on: false,
            grid: 0.0,
            angle_on: false,
            angle: 15.0,
            size_on: true,
            size: 0.05,
            local: false,
            surface: false,
        }
    }
}

/// Шаги сетки на выбор, м.
pub(in crate::editor::ui) const GRID_STEPS: [f64; 6] = [0.01, 0.05, 0.1, 0.25, 0.5, 1.0];
/// Шаги поворота на выбор, градусы.
pub(in crate::editor::ui) const ANGLE_STEPS: [f64; 4] = [5.0, 15.0, 45.0, 90.0];
/// Шаги размера на выбор, доли.
pub(in crate::editor::ui) const SIZE_STEPS: [f64; 4] = [0.01, 0.05, 0.1, 0.25];
