//! Правка треугольной модели (С.9ж): размер, поворот, точка опоры, материалы, меньше
//! треугольников. Исходник остаётся в памяти, а на подставке стоит файл с правками,
//! собранный в другом потоке, — тот самый, что запишет «Сохранить».

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use glam::{Quat, Vec3};
use reyvec_files::import::{MeshSettings, Up};
use reyvec_mesh_import::edit::{
    Collision, Cut, Dab, Deform, Edits, Figure, Lods, Material, MaterialEdit, Normals, Paint,
    Piece, PieceKey, Pull, Reshape, Source, Texture,
};
use reyvec_mesh_import::picture;
use reyvec_sdf::model3d::from_bytes_turned;

use crate::import::{Job, Temp};
use crate::mesh::MeshView;

/// Отмен храним не больше.
const UNDO: usize = 200;

/// Точка, за которую модель ставят в сцену.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Pivot {
    #[default]
    AsFile,
    Bottom,
    Center,
}

/// Фигура, которую вырезают или прибавляют, в осях и метрах подставки.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StandCut {
    pub figure: Figure,
    pub add: bool,
    pub center: Vec3,
    pub size: Vec3,
}

/// Правки, как их видит человек.
#[derive(Clone, Debug, PartialEq)]
pub struct Edit {
    pub scale: f32,
    pub turn: Quat,
    pub pivot: Pivot,
    /// Доля треугольников, которая остаётся.
    pub keep: f32,
    /// Только то, что меняли; ключ — номер материала в файле.
    pub materials: BTreeMap<Option<usize>, MaterialEdit>,
    /// Отражение по ширине, высоте, глубине (оси подставки, после поворота).
    pub mirror: [bool; 3],
    pub normals: Normals,
    /// Убранные куски.
    pub hidden: BTreeSet<PieceKey>,
    /// Пересобрать сетку ровной.
    pub remesh: bool,
    /// Подробность новой сетки: вокселей вдоль самой длинной стороны.
    pub detail: u32,
    /// Толще (меньше нуля — тоньше), метры.
    pub grow: f32,
    pub cuts: Vec<StandCut>,
    /// Скрутка вокруг вертикали снизу доверху, градусы.
    pub twist: f32,
    /// Изгиб вправо снизу доверху, градусы.
    pub bend: f32,
    /// Во сколько раз верх уже низа.
    pub taper: f32,
    /// Потянули мышью (оси и метры подставки), по порядку.
    pub pulls: Vec<Pull>,
    /// Мазки кисти материала (Мт.4а), оси и метры подставки, по порядку.
    pub paints: Vec<Dab>,
    /// Дальние версии (С.9п).
    pub lods: Lods,
    /// Формы столкновений (С.9п).
    pub collision: Collision,
}

impl Edit {
    /// Будет ли сетка строиться заново через объём.
    pub fn reshaped(&self) -> bool {
        self.remesh || self.grow != 0.0 || !self.cuts.is_empty()
    }
}

impl Default for Edit {
    fn default() -> Self {
        Self {
            scale: 1.0,
            turn: Quat::IDENTITY,
            pivot: Pivot::AsFile,
            keep: 1.0,
            materials: BTreeMap::new(),
            mirror: [false; 3],
            normals: Normals::Keep,
            hidden: BTreeSet::new(),
            remesh: false,
            detail: reyvec_mesh_import::edit::DETAIL,
            grow: 0.0,
            cuts: Vec::new(),
            twist: 0.0,
            bend: 0.0,
            taper: 1.0,
            pulls: Vec::new(),
            paints: Vec::new(),
            lods: Lods::Keep,
            collision: Collision::Keep,
        }
    }
}

impl Edit {
    pub fn material(&mut self, key: Option<usize>, change: impl FnOnce(&mut MaterialEdit)) {
        let e = self.materials.entry(key).or_default();
        change(e);
        if *e == MaterialEdit::default() {
            self.materials.remove(&key);
        }
    }
}

/// Исходник правок: из него и правок в любой момент собирается новый файл.
pub struct Base {
    bytes: Vec<u8>,
    source: Source,
    /// Записка импорта рядом с файлом: движок применит её после наших правок.
    note: MeshSettings,
    /// Вершины треугольников в настоящем размере.
    points: Vec<Vec3>,
    pub triangles: usize,
    pub materials: Vec<Material>,
    /// Куски модели, крупные первыми.
    pub pieces: Vec<Piece>,
    /// Сколько треугольников движок рисует у этой модели (С.9е: со скелетом меньше).
    pub limit: usize,
    /// Сколько в файле дальних версий и форм столкновений (С.9п).
    pub far: (usize, usize),
}

fn bounds(points: impl IntoIterator<Item = Vec3>) -> (Vec3, Vec3) {
    points
        .into_iter()
        .fold((Vec3::INFINITY, Vec3::NEG_INFINITY), |(lo, hi), p| {
            (lo.min(p), hi.max(p))
        })
}

impl Base {
    pub fn new(bytes: Vec<u8>, note: MeshSettings, points: Vec<Vec3>) -> Result<Self, String> {
        let source = Source::parse(&bytes)?;
        let mut pieces = source.pieces();
        pieces.sort_by_key(|p| std::cmp::Reverse(p.triangles * p.uses));
        Ok(Self {
            pieces,
            materials: source.materials(),
            far: source.far_counts(),
            triangles: points.len() / 3,
            limit: reyvec_sdf::mesh3d::MAX_TRIANGLES,
            bytes,
            source,
            note,
            points,
        })
    }

    /// Ширина, высота и глубина после поворота, без нового размера.
    pub fn turned_size(&self, turn: Quat) -> Vec3 {
        let (lo, hi) = bounds(self.points.iter().map(|p| turn * *p));
        hi - lo
    }

    /// Файл модели с правками.
    pub fn build(&self, e: &Edit) -> Result<Vec<u8>, String> {
        if *e == Edit::default() {
            return Ok(self.bytes.clone());
        }
        self.source.apply(&self.edits(e)?)
    }

    /// Границы куска `key` на подставке с правками `e` (в настоящем размере), даже
    /// если его убрали: видно, где он был.
    pub fn piece_bounds(&self, e: &Edit, key: PieceKey) -> Result<(Vec3, Vec3), String> {
        let mut edits = self.edits(e)?;
        edits.hidden = self
            .pieces
            .iter()
            .map(|p| p.key)
            .filter(|k| *k != key)
            .collect();
        edits.keep = 1.0;
        edits.normals = Normals::Keep;
        edits.materials.values_mut().for_each(|m| m.remove = false);
        let glb = self.source.apply(&edits)?;
        let m = from_bytes_turned(&glb, None, self.note.scale, self.note.up == Up::Z)?;
        Ok(bounds(
            m.parts
                .iter()
                .flat_map(|p| p.triangles.iter().flatten())
                .copied(),
        ))
    }

    /// Правки для файла: то, что человек сделал на глаз, в осях и размере файла.
    fn edits(&self, e: &Edit) -> Result<Edits, String> {
        let mut edits = Edits {
            materials: e.materials.clone(),
            keep: e.keep,
            hidden: e.hidden.clone(),
            normals: e.normals,
            lods: e.lods,
            collision: e.collision,
            ..Default::default()
        };
        let mirror = Vec3::from(e.mirror.map(|m| if m { -1.0 } else { 1.0 }));
        let mut shift = Vec3::ZERO;
        if e.pivot != Pivot::AsFile {
            let place = |p: Vec3| mirror * (e.turn * p * e.scale);
            let (lo, hi) = if e.materials.values().any(|m| m.remove) || !e.hidden.is_empty() {
                // Убранное в границы не входит.
                let left = self.source.apply(&edits)?;
                let up = self.note.up == Up::Z;
                let m = from_bytes_turned(&left, None, self.note.scale, up)?;
                let points = m.parts.iter().flat_map(|p| p.triangles.iter().flatten());
                bounds(points.map(|p| place(*p)))
            } else {
                bounds(self.points.iter().map(|p| place(*p)))
            };
            shift = -(lo + hi) * 0.5;
            if e.pivot == Pivot::Bottom {
                shift.y = -lo.y;
            }
        }
        // Правки человек делает на глаз, то есть после записки импорта, а в файл они
        // ложатся до неё.
        let note = match self.note.up {
            Up::Y => Quat::IDENTITY,
            Up::Z => Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2),
        };
        edits.scale = e.scale;
        edits.turn = note.inverse() * e.turn * note;
        edits.shift = note.inverse() * shift / self.note.scale;
        // Ось подставки — в оси файла (записка поворачивает только на прямой угол).
        let m = glam::Mat3::from_quat(note.inverse())
            * glam::Mat3::from_diagonal(mirror)
            * glam::Mat3::from_quat(note);
        edits.mirror = Vec3::new(m.x_axis.x, m.y_axis.y, m.z_axis.z).round();
        if e.turn == Quat::IDENTITY {
            edits.turn = Quat::IDENTITY;
        }
        // Подставка = записка × узел правки × прежний узел × сетка: фигуры, толщина и
        // размер картинки «кубом» идут обратным путём в оси сетки.
        let stand = glam::Mat4::from_scale(Vec3::splat(self.note.scale))
            * glam::Mat4::from_quat(note)
            * glam::Mat4::from_translation(edits.shift)
            * glam::Mat4::from_scale(edits.mirror)
            * glam::Mat4::from_quat(edits.turn)
            * glam::Mat4::from_scale(Vec3::splat(edits.scale))
            * self.source.place_matrix();
        let k = stand.determinant().abs().cbrt().max(1e-12);
        for m in edits.materials.values_mut() {
            m.cube = m.cube.map(|tile| tile / k);
            m.unwrap = m.unwrap.map(|tile| tile / k);
        }
        edits.paint = Paint {
            to_space: stand,
            dabs: e.paints.clone(),
        };
        let deformed = (e.twist, e.bend, e.taper) != (0.0, 0.0, 1.0) || !e.pulls.is_empty();
        if e.reshaped() || deformed {
            let back = stand.inverse();
            edits.deform = Deform {
                to_space: stand,
                twist: e.twist,
                bend: e.bend,
                taper: e.taper,
                pulls: e.pulls.clone(),
            };
            if !e.reshaped() {
                return Ok(edits);
            }
            edits.reshape = Reshape {
                detail: e.detail,
                grow: e.grow / k,
                remesh: e.remesh,
                cuts: e
                    .cuts
                    .iter()
                    .map(|c| {
                        let m = back
                            * glam::Mat4::from_translation(c.center)
                            * glam::Mat4::from_scale((c.size * 0.5).max(Vec3::splat(1e-6)));
                        let (half, turn, center) = m.to_scale_rotation_translation();
                        Cut {
                            figure: c.figure,
                            add: c.add,
                            center,
                            turn,
                            half: half.abs(),
                        }
                    })
                    .collect(),
            };
        }
        Ok(edits)
    }
}

/// Границы: нижний и верхний углы.
pub type Box3 = (Vec3, Vec3);

pub struct Tools {
    pub base: Arc<Base>,
    pub edit: Edit,
    /// Что стоит на подставке.
    shown: Edit,
    /// Что записано в файл; `None` — в файле другое или его ещё нет.
    pub written: Option<Edit>,
    /// С чем модель открылась: слишком подробная показана упрощённой.
    pub auto: Edit,
    /// Вернули исходный вид, но ещё не записали.
    pub reverted: bool,
    undo: Vec<Edit>,
    redo: Vec<Edit>,
    /// Последняя правка, попавшая в отмену (ползунок ведут — это одна правка).
    settled: Edit,
    job: Option<(Job<MeshView>, Edit)>,
    /// Размер после поворота, посчитанный для этого поворота.
    turned: (Quat, Vec3),
    /// На сколько градусов поворачивают кнопки.
    pub step: f32,
    /// Кусок, выбранный в списке: на подставке он обведён.
    pub picked: Option<PieceKey>,
    /// Рамка выбранного куска для правок, что на подставке.
    pub outline: Option<(PieceKey, Edit, Result<Box3, String>)>,
    outline_job: Option<(Job<Box3>, PieceKey, Edit)>,
    /// Левая кнопка тянет модель, а не вращает камеру.
    pub pull_mode: bool,
    /// Показать формы столкновений линиями (С.9п).
    pub show_hulls: bool,
    /// Размер области, доля размера модели.
    pub pull_size: f32,
    /// Тянут сейчас: точка, за которую взялись (на подставке).
    pub dragging: Option<Vec3>,
    /// Кисть материала (Мт.4а): что кладёт и красят ли сейчас.
    pub brush: Brush,
}

/// Кисть материала (Мт.4а): материал Matsynth и его ручки.
#[derive(Clone, Debug, PartialEq)]
pub struct Brush {
    /// Левая кнопка красит, а не вращает камеру.
    pub on: bool,
    /// Имя материала (`oak`, `pine`…).
    pub matter: String,
    pub burn: f32,
    pub wet: f32,
    pub wear: f32,
    /// Размер кисти, доля размера модели.
    pub size: f32,
    /// Ведут мазок сейчас.
    pub painting: bool,
}

impl Default for Brush {
    fn default() -> Self {
        Self {
            on: false,
            matter: "oak".into(),
            burn: 0.0,
            wet: 0.0,
            wear: 0.0,
            size: 0.08,
            painting: false,
        }
    }
}

impl Brush {
    /// Мазок в точке `at` подставки радиусом `radius`: имя материала для движка и его
    /// простой цвет.
    pub fn dab(&self, at: Vec3, radius: f32) -> Dab {
        use reyvec_sdf::solid_material::{average_color, entry_from_model_name, model_name};
        let name = model_name(&self.matter, self.burn, self.wet, self.wear);
        let color = entry_from_model_name(&name)
            .and_then(Result::ok)
            .and_then(|e| e.resolve().ok())
            .map_or([0.5; 3], |s| average_color(&s));
        Dab {
            at,
            radius,
            name,
            color,
        }
    }
}

impl Tools {
    pub fn new(base: Base, edit: Edit, written: Option<Edit>) -> Self {
        Self {
            turned: (edit.turn, base.turned_size(edit.turn)),
            base: Arc::new(base),
            shown: edit.clone(),
            auto: edit.clone(),
            settled: edit.clone(),
            edit,
            written,
            reverted: false,
            undo: Vec::new(),
            redo: Vec::new(),
            job: None,
            step: 90.0,
            picked: None,
            outline: None,
            outline_job: None,
            pull_mode: false,
            show_hulls: true,
            pull_size: 0.15,
            dragging: None,
            brush: Brush::default(),
        }
    }

    /// Есть ли что записывать.
    pub fn unwritten(&self) -> bool {
        self.written.as_ref() != Some(&self.edit)
    }

    /// Пропадёт ли работа, если закрыть без записи.
    pub fn dirty(&self) -> bool {
        self.unwritten() && (self.reverted || self.edit != self.auto)
    }

    /// Ширина, высота и глубина с правками.
    pub fn size(&mut self) -> Vec3 {
        if self.turned.0 != self.edit.turn {
            self.turned = (self.edit.turn, self.base.turned_size(self.edit.turn));
        }
        self.turned.1 * self.edit.scale
    }

    /// Правку довели до конца (кнопку мыши отпустили): она становится одной отменой.
    pub fn settle(&mut self) {
        if self.edit != self.settled {
            let old = std::mem::replace(&mut self.settled, self.edit.clone());
            self.undo.push(old);
            if self.undo.len() > UNDO {
                self.undo.remove(0);
            }
            self.redo.clear();
        }
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty() || self.edit != self.settled
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty() && self.edit == self.settled
    }

    pub fn undo(&mut self) {
        self.settle();
        if let Some(old) = self.undo.pop() {
            self.redo.push(std::mem::replace(&mut self.edit, old));
            self.settled = self.edit.clone();
        }
    }

    pub fn redo(&mut self) {
        if self.can_redo()
            && let Some(new) = self.redo.pop()
        {
            self.undo.push(std::mem::replace(&mut self.edit, new));
            self.settled = self.edit.clone();
        }
    }

    pub fn turn(&mut self, axis: Vec3, degrees: f32) {
        let q = Quat::from_axis_angle(axis, degrees.to_radians()) * self.edit.turn;
        // Полный круг — ровно «без поворота», а не почти.
        self.edit.turn = if q.dot(Quat::IDENTITY).abs() > 0.999_999 {
            Quat::IDENTITY
        } else {
            q.normalize()
        };
    }

    /// Картинка материала из файла.
    pub fn paint(&mut self, key: Option<usize>, file: &Path) -> Result<(), String> {
        let name = file.file_name().unwrap_or_default().to_string_lossy();
        let fail = |e: String| format!("картинка «{name}»: {e}");
        let bytes = std::fs::read(file).map_err(|e| fail(e.to_string()))?;
        let (bytes, _) = picture::for_gltf(bytes).map_err(fail)?;
        if picture::size(&bytes).is_none() {
            return Err(fail("не читается".into()));
        }
        let new = Texture::New(Arc::new(bytes));
        self.edit.material(key, |m| m.texture = new);
        Ok(())
    }

    /// Собрать модель для подставки заново, если правки поменялись. Готовая модель
    /// приходит ответом.
    pub fn poll(&mut self) -> Option<Result<MeshView, String>> {
        let ready = self.job.as_ref().and_then(|(j, _)| j.poll());
        if ready.is_some()
            && let Some((_, edit)) = self.job.take()
        {
            // И после ошибки: иначе она повторялась бы каждый кадр.
            self.shown = edit;
        }
        if self.job.is_none() && self.edit != self.shown {
            let (base, edit) = (self.base.clone(), self.edit.clone());
            let work = move || look(&base, &edit);
            self.job = Some((Job::start(work), self.edit.clone()));
        }
        self.poll_outline();
        ready
    }

    fn poll_outline(&mut self) {
        if let Some((job, key, edit)) = &self.outline_job
            && let Some(r) = job.poll()
        {
            self.outline = Some((*key, edit.clone(), r));
            self.outline_job = None;
        }
        let Some(key) = self.picked else {
            self.outline = None;
            return;
        };
        let fresh = |k: &PieceKey, e: &Edit| *k == key && *e == self.shown;
        let done = self.outline.as_ref().is_some_and(|(k, e, _)| fresh(k, e));
        let going = self
            .outline_job
            .as_ref()
            .is_some_and(|(_, k, e)| fresh(k, e));
        if !done && !going && self.outline_job.is_none() {
            let (base, edit) = (self.base.clone(), self.shown.clone());
            let work = move || base.piece_bounds(&edit, key);
            self.outline_job = Some((Job::start(work), key, self.shown.clone()));
        }
    }

    pub fn busy(&self) -> bool {
        self.job.is_some()
    }
}

/// Записать файл с правками во временную папку.
pub fn temp_file(base: &Base, edit: &Edit) -> Result<(PathBuf, Temp), String> {
    let glb = base.build(edit)?;
    let fail = |e: std::io::Error| format!("временный файл модели: {e}");
    let temp = Temp::new().map_err(fail)?;
    let path = temp.path().join("model.glb");
    std::fs::write(&path, glb).map_err(fail)?;
    Ok((path, temp))
}

/// Модель с правками для подставки.
pub fn look(base: &Base, edit: &Edit) -> Result<MeshView, String> {
    let (path, temp) = temp_file(base, edit)?;
    let mut m = MeshView::look(&path, base.note)?;
    m.temp = Some(temp);
    Ok(m)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::import::tests::dir;
    use crate::mesh::tests::repo;

    fn tools(m: &mut MeshView) -> &mut Tools {
        m.tools.as_mut().unwrap()
    }

    /// Границы модели так, как её поставит в сцену движок.
    fn placed(m: &MeshView, note: MeshSettings) -> (Vec3, Vec3) {
        let bytes = std::fs::read(&m.path).unwrap();
        let model = from_bytes_turned(&bytes, None, note.scale, note.up == Up::Z).unwrap();
        let all = model
            .parts
            .iter()
            .flat_map(|p| p.triangles.iter().flatten());
        bounds(all.copied())
    }

    #[test]
    fn slider_is_one_undo_and_a_full_turn_is_none() {
        let mut m = MeshView::open(&repo("scenes/3d/models/crate.glb")).unwrap();
        let t = tools(&mut m);
        for k in 1..5 {
            t.edit.scale = k as f32;
        }
        t.settle();
        for _ in 0..4 {
            t.turn(Vec3::Y, 90.0);
        }
        assert_eq!(t.edit.turn, Quat::IDENTITY);
        t.turn(Vec3::X, 45.0);
        t.undo();
        assert_eq!((t.edit.turn, t.edit.scale), (Quat::IDENTITY, 4.0));
        assert!(t.dirty() && t.can_redo());
        t.undo();
        assert!(!t.dirty() && !t.can_undo());
        t.redo();
        assert_eq!(t.edit.scale, 4.0);
        m.finish().unwrap();
        assert!((m.size.y / 4.0 - tools(&mut m).base.turned_size(Quat::IDENTITY).y).abs() < 1e-3);
    }

    /// Опора и поворот верны и у файла с запиской «вверх смотрит Z, размер 0,01».
    #[test]
    fn pivot_goes_where_asked_even_with_an_import_note() {
        let dir = dir("pivot");
        let file = dir.join("a.glb");
        std::fs::copy(repo("scenes/3d/models/machine.glb"), &file).unwrap();
        for note in [
            MeshSettings::default(),
            MeshSettings {
                scale: 0.25,
                up: Up::Z,
            },
        ] {
            let settings = reyvec_files::import::ImportSettings::Mesh(note);
            reyvec_files::import::write_settings(&file, &settings).unwrap();
            let mut m = MeshView::open(&file).unwrap();
            let before = tools(&mut m).size();
            let t = tools(&mut m);
            t.edit.scale = 3.0;
            t.edit.pivot = Pivot::Bottom;
            t.turn(Vec3::Y, 90.0);
            m.finish().unwrap();
            let (lo, hi) = placed(&m, note);
            assert!(lo.y.abs() < 1e-3, "{lo}");
            assert!((lo + hi).x.abs() < 1e-3 && (lo + hi).z.abs() < 1e-3);
            let size = hi - lo;
            let want = Vec3::new(before.z, before.y, before.x) * 3.0;
            assert!(size.distance(want) < 1e-2, "{size} {want}");
            tools(&mut m).edit.pivot = Pivot::Center;
            m.finish().unwrap();
            let (lo, hi) = placed(&m, note);
            assert!((lo + hi).length() < 1e-3);
        }
        std::fs::remove_dir_all(&dir).ok();
    }

    /// Зеркало по оси подставки и убранный кусок — и с запиской «вверх смотрит Z».
    #[test]
    fn mirror_and_pieces_work_in_stand_axes() {
        let dir = dir("mirror");
        let file = dir.join("a.glb");
        std::fs::copy(repo("scenes/3d/models/machine.glb"), &file).unwrap();
        let note = MeshSettings {
            scale: 0.5,
            up: Up::Z,
        };
        let settings = reyvec_files::import::ImportSettings::Mesh(note);
        reyvec_files::import::write_settings(&file, &settings).unwrap();
        let mut m = MeshView::open(&file).unwrap();
        let (lo, hi) = placed(&m, note);
        let t = tools(&mut m);
        t.edit.mirror = [false, true, false];
        m.finish().unwrap();
        let (lo2, hi2) = placed(&m, note);
        assert!(
            (lo2.y + hi.y).abs() < 1e-3 && (hi2.y + lo.y).abs() < 1e-3,
            "{lo} {hi} {lo2} {hi2}"
        );
        assert!((lo2.x - lo.x).abs() < 1e-3 && (lo2.z - lo.z).abs() < 1e-3);
        let t = tools(&mut m);
        let pieces = t.base.pieces.clone();
        assert!(pieces.len() > 1, "{}", pieces.len());
        let all = t.base.triangles;
        t.edit.mirror = [false; 3];
        t.edit.hidden.insert(pieces[0].key);
        t.edit.pivot = Pivot::Bottom;
        m.finish().unwrap();
        assert_eq!(
            m.triangle_count(),
            all - pieces[0].triangles * pieces[0].uses
        );
        assert!(placed(&m, note).0.y.abs() < 1e-3);
        // Убранный кусок можно выбрать: рамка показывает, где он был.
        let t = tools(&mut m);
        t.picked = Some(pieces[0].key);
        let (plo, phi) = loop {
            t.poll();
            match &t.outline {
                Some((_, _, r)) => break r.clone().unwrap(),
                None => std::thread::sleep(std::time::Duration::from_millis(2)),
            }
        };
        let piece = phi - plo;
        assert!(
            piece.min_element() >= 0.0 && piece.max_element() > 1e-3,
            "{plo} {phi}"
        );
        assert!(piece.max_element() <= (hi - lo).max_element() + 1e-3);
        std::fs::remove_dir_all(&dir).ok();
    }

    /// Фигура встаёт туда, где её видно на подставке, при любых записке, повороте и размере.
    #[test]
    fn figures_land_where_shown() {
        let dir = dir("figures");
        let file = dir.join("a.glb");
        std::fs::copy(repo("scenes/3d/models/machine.glb"), &file).unwrap();
        let note = MeshSettings {
            scale: 0.5,
            up: Up::Z,
        };
        let settings = reyvec_files::import::ImportSettings::Mesh(note);
        reyvec_files::import::write_settings(&file, &settings).unwrap();
        let mut m = MeshView::open(&file).unwrap();
        let t = tools(&mut m);
        t.turn(Vec3::Y, 90.0);
        t.edit.scale = 2.0;
        t.edit.mirror = [true, false, false];
        m.finish().unwrap();
        let (lo, hi) = placed(&m, note);
        let top = Vec3::new((lo.x + hi.x) * 0.5, hi.y + 0.5, lo.z + 0.3);
        let t = tools(&mut m);
        t.edit.detail = 96;
        t.edit.cuts.push(StandCut {
            figure: Figure::Box,
            add: true,
            center: top,
            size: Vec3::new(0.4, 1.0, 0.4),
        });
        m.finish().unwrap();
        let (lo2, hi2) = placed(&m, note);
        let voxel = (hi - lo).max_element() / 96.0 * 1.5;
        assert!((hi2.y - (top.y + 0.5)).abs() < voxel, "{hi2} {top}");
        assert!(
            (lo2.z - lo.z).abs() < voxel && (lo2.x - lo.x).abs() < voxel,
            "{lo2} {lo}"
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    /// Сужение идёт вдоль высоты подставки и с запиской «вверх смотрит Z».
    #[test]
    fn taper_follows_stand_height() {
        let dir = dir("taper");
        let file = dir.join("a.glb");
        std::fs::copy(repo("scenes/3d/models/crate.glb"), &file).unwrap();
        let note = MeshSettings {
            scale: 2.0,
            up: Up::Z,
        };
        let settings = reyvec_files::import::ImportSettings::Mesh(note);
        reyvec_files::import::write_settings(&file, &settings).unwrap();
        let mut m = MeshView::open(&file).unwrap();
        tools(&mut m).edit.taper = 0.5;
        m.finish().unwrap();
        let bytes = std::fs::read(&m.path).unwrap();
        let model = from_bytes_turned(&bytes, None, note.scale, true).unwrap();
        let all: Vec<Vec3> = model
            .parts
            .iter()
            .flat_map(|p| p.triangles.iter().flatten().copied())
            .collect();
        let (lo, hi) = bounds(all.iter().copied());
        let width = |top: bool| {
            let row = all.iter().filter(|p| (p.y > (lo.y + hi.y) * 0.5) == top);
            let (a, b) = bounds(row.copied());
            b.x - a.x
        };
        let (bottom, top) = (width(false), width(true));
        assert!((top / bottom - 0.5).abs() < 0.05, "{bottom} {top}");
        std::fs::remove_dir_all(&dir).ok();
    }

    /// Потянутая вершина едет туда, куда тянули на подставке.
    #[test]
    fn pull_moves_the_shown_point() {
        let dir = dir("pull");
        let file = dir.join("a.glb");
        std::fs::copy(repo("scenes/3d/models/machine.glb"), &file).unwrap();
        let note = MeshSettings {
            scale: 0.5,
            up: Up::Z,
        };
        let settings = reyvec_files::import::ImportSettings::Mesh(note);
        reyvec_files::import::write_settings(&file, &settings).unwrap();
        let mut m = MeshView::open(&file).unwrap();
        let points = |m: &MeshView| -> Vec<Vec3> {
            let bytes = std::fs::read(&m.path).unwrap();
            let model = from_bytes_turned(&bytes, None, note.scale, true).unwrap();
            let all = model
                .parts
                .iter()
                .flat_map(|p| p.triangles.iter().flatten());
            all.copied().collect()
        };
        let top = points(&m)
            .into_iter()
            .max_by(|a, b| a.y.total_cmp(&b.y))
            .unwrap();
        let t = tools(&mut m);
        t.turn(Vec3::Y, 90.0);
        m.finish().unwrap();
        let top = points(&m)
            .into_iter()
            .find(|p| (p.y - top.y).abs() < 1e-4)
            .unwrap();
        // Луч сверху задевает модель на её верху (оси подставки).
        let (lo, hi) = m.real_bounds();
        let above = ((lo + hi) * 0.5).with_y(hi.y + 10.0) * m.view_scale + m.at.shift;
        let hit = m.pick(above, -Vec3::Y).unwrap();
        assert!(
            ((hit.y - m.at.shift.y) / m.view_scale - hi.y).abs() < 0.2,
            "{hit}"
        );
        assert!(m.pick(above, Vec3::Y).is_none());
        tools(&mut m).edit.pulls.push(Pull {
            at: top,
            radius: 0.01,
            by: Vec3::new(0.0, 0.3, 0.1),
        });
        m.finish().unwrap();
        let moved = top + Vec3::new(0.0, 0.3, 0.1);
        assert!(
            points(&m).iter().any(|p| p.distance(moved) < 1e-3),
            "{moved}"
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    /// «Развернуть» тоже меряет картинку в метрах подставки: у ящика грани плоские,
    /// куски ложатся без растяжек, длины на картинке — длины на модели.
    #[test]
    fn unwrap_tile_is_in_stand_metres() {
        let dir = dir("unwrap");
        let file = dir.join("a.glb");
        std::fs::copy(repo("scenes/3d/models/crate.glb"), &file).unwrap();
        let mut m = MeshView::open(&file).unwrap();
        let t = tools(&mut m);
        t.edit.scale = 2.0;
        let key = t.base.materials[0].index;
        t.edit.material(key, |e| e.unwrap = Some(0.25));
        m.finish().unwrap();
        let bytes = std::fs::read(&m.path).unwrap();
        let model = from_bytes_turned(&bytes, None, 1.0, true).unwrap();
        let part = model.parts.iter().find(|p| !p.uvs.is_empty()).unwrap();
        for (t, uv) in part.triangles.iter().zip(&part.uvs) {
            for (a, b) in [(0, 1), (1, 2), (2, 0)] {
                let (dp, du) = ((t[b] - t[a]).length(), (uv[b] - uv[a]).length());
                assert!((du * 0.25 - dp).abs() < 1e-2 * dp.max(0.01), "{dp} {du}");
            }
        }
        std::fs::remove_dir_all(&dir).ok();
    }

    /// Размер картинки «кубом» — в метрах подставки, при любых записке и размере.
    #[test]
    fn cube_tile_is_in_stand_metres() {
        let dir = dir("cube");
        let file = dir.join("a.glb");
        std::fs::copy(repo("scenes/3d/models/crate.glb"), &file).unwrap();
        let note = MeshSettings {
            scale: 0.25,
            up: Up::Z,
        };
        let settings = reyvec_files::import::ImportSettings::Mesh(note);
        reyvec_files::import::write_settings(&file, &settings).unwrap();
        let mut m = MeshView::open(&file).unwrap();
        let t = tools(&mut m);
        t.edit.scale = 3.0;
        let key = t.base.materials[0].index;
        t.edit.material(key, |e| e.cube = Some(0.2));
        m.finish().unwrap();
        let bytes = std::fs::read(&m.path).unwrap();
        let model = from_bytes_turned(&bytes, None, note.scale, true).unwrap();
        let part = model.parts.iter().find(|p| !p.uvs.is_empty()).unwrap();
        for (t, uv) in part.triangles.iter().zip(&part.uvs) {
            let (dp, du) = ((t[1] - t[0]).length(), (uv[1] - uv[0]).length());
            assert!((du * 0.2 - dp).abs() < 1e-3, "{dp} {du}");
        }
        std::fs::remove_dir_all(&dir).ok();
    }

    /// Мт.4а: кисть кладёт сплошной материал на часть модели; движок читает его из
    /// файла без правок сцены, а нетронутая часть остаётся прежней.
    #[test]
    fn brush_paints_a_solid_material_the_engine_reads() {
        let dir = dir("brush");
        let file = dir.join("a.glb");
        std::fs::copy(repo("scenes/3d/models/crate.glb"), &file).unwrap();
        let mut m = MeshView::open(&file).unwrap();
        let (lo, hi) = m.real_bounds();
        let t = tools(&mut m);
        let brush = crate::tools::Brush {
            matter: "oak".into(),
            burn: 0.4,
            ..Default::default()
        };
        // Верхняя половина ящика.
        let top = (lo + hi) * 0.5 + Vec3::Y * (hi.y - lo.y) * 0.5;
        t.edit.paints.push(brush.dab(top, (hi.y - lo.y) * 0.5));
        m.finish().unwrap();
        let bytes = std::fs::read(&m.path).unwrap();
        let model = from_bytes_turned(&bytes, None, 1.0, false).unwrap();
        let names: Vec<&str> = model.parts.iter().map(|p| p.material.as_str()).collect();
        assert!(names.contains(&"matter:oak,burn=0.40"), "{names:?}");
        assert!(names.iter().any(|n| !n.starts_with("matter:")), "{names:?}");
        let scene = format!(
            "(format: \"reyvec-space\", version: 1, meshes: [(name: \"ящик\", mesh: \
             Model(file: {:?}))])",
            m.path.display().to_string()
        );
        let scene = reyvec_space::SpaceScene::parse_in(&scene, Some(&dir)).unwrap();
        let solid: Vec<_> = scene.materials.iter().filter_map(|m| m.solid).collect();
        assert_eq!(solid.len(), 1);
        assert!((solid[0].burn - 0.4).abs() < 1e-6);
        std::fs::remove_dir_all(&dir).ok();
    }

    /// С.9п: дальние версии и формы столкновений строятся при сборке, на подставке
    /// видны линиями, а в файле их считает «Как в файле».
    #[test]
    fn far_versions_and_collision_reach_the_stand() {
        let dir = dir("far");
        let file = dir.join("a.glb");
        std::fs::copy(repo("scenes/3d/models/machine.glb"), &file).unwrap();
        let mut m = MeshView::open(&file).unwrap();
        assert!(m.hull_edges.is_empty() && m.lod_triangles.is_empty());
        let t = tools(&mut m);
        assert_eq!(t.base.far, (0, 0));
        t.edit.lods = Lods::Make(2);
        t.edit.collision = Collision::Box;
        m.finish().unwrap();
        assert_eq!(m.lod_triangles.len(), 2);
        assert!(m.lod_triangles[1] < m.lod_triangles[0]);
        assert_eq!(m.hull_edges.len(), 12, "у коробки двенадцать рёбер");
        // Коробка обнимает модель на подставке.
        let top = m
            .hull_edges
            .iter()
            .flatten()
            .map(|p| p.y)
            .fold(f32::MIN, f32::max);
        let (_, hi) = m.real_bounds();
        assert!((top - hi.y * m.view_scale).abs() < 1e-3, "{top} {hi}");
        let other = dir.join("b.glb");
        std::fs::copy(&m.path, &other).unwrap();
        let again = MeshView::open(&other).unwrap();
        assert_eq!(again.tools.as_ref().unwrap().base.far, (2, 1));
        std::fs::remove_dir_all(&dir).ok();
    }

    /// Волнистый лист `n`×`n` клеток.
    fn sheet(n: usize) -> String {
        let mut t = String::new();
        for y in 0..=n {
            for x in 0..=n {
                let (x, y) = (x as f32 / n as f32, y as f32 / n as f32);
                t += &format!("v {x} {} {y}\n", (x * 9.0).sin() * 0.1);
            }
        }
        for y in 0..n {
            for x in 1..=n {
                let a = y * (n + 1) + x;
                t += &format!("f {} {} {} {}\n", a, a + n + 1, a + n + 2, a + 1);
            }
        }
        t
    }

    #[test]
    fn heavy_model_is_shown_simplified_and_saved_on_demand() {
        let dir = dir("heavy");
        let obj = dir.join("a.obj");
        std::fs::write(&obj, sheet(370)).unwrap();
        let file = dir.join("a.glb");
        let made = reyvec_mesh_import::convert_file(&obj).unwrap();
        std::fs::write(&file, made.glb).unwrap();
        let mut m = MeshView::open(&file).unwrap();
        // С.9е: модель без скелета — до 262 144 треугольников, лист 370 × 370 больше.
        assert_eq!(tools(&mut m).base.triangles, 273_800);
        assert!(m.triangle_count() <= reyvec_sdf::mesh3d::MAX_TRIANGLES);
        assert!(m.triangle_count() > 200_000);
        // Человек ничего не менял: закрыть можно без вопроса, но записать есть что.
        assert!(!m.dirty() && tools(&mut m).unwritten());
        m.write().unwrap();
        let m = MeshView::open(&file).unwrap();
        assert!(!m.tools.as_ref().unwrap().unwritten());
        // Из чужого формата — так же.
        assert!(crate::import::open_file(&obj).unwrap().tools.is_ok());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn picture_and_colour_reach_the_stand() {
        let dir = dir("paint");
        let mut m = MeshView::open(&repo("scenes/3d/models/crate.glb")).unwrap();
        let t = tools(&mut m);
        let key = t.base.materials[0].index;
        let bad = dir.join("x.png");
        std::fs::write(&bad, b"oops").unwrap();
        assert!(t.paint(key, &bad).is_err());
        assert!(!t.dirty());
        // TGA 2×2 одного цвета.
        let mut tga = vec![0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 2, 0, 2, 0, 24, 0];
        tga.extend([30, 200, 10].repeat(4));
        let good = dir.join("y.tga");
        std::fs::write(&good, tga).unwrap();
        t.paint(key, &good).unwrap();
        t.edit.material(key, |e| e.color = Some([0.5, 0.5, 0.5]));
        m.finish().unwrap();
        assert!(m.materials.iter().any(|m| m.texture == Some([2, 2])));
        let t = tools(&mut m);
        t.edit.material(key, |e| {
            e.color = None;
            e.texture = Texture::Keep;
        });
        assert!(!t.dirty(), "вернули как было");
        std::fs::remove_dir_all(&dir).ok();
    }
}
